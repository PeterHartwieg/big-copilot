using System;
using System.Globalization;
using System.Collections.Concurrent;
using System.Net;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace BigCopilotLink
{
    public sealed class LinkHttpServer
    {
        private const int MainThreadWaitMs = 3000;

        private const string ExposeHeaders =
            "ETag, X-Game-Link-Stamp, X-Game-Link-Day, X-Game-Link-Character, Retry-After";

        private static readonly Regex LoopbackOrigin = new Regex(
            @"^http://(?:127\.0\.0\.1|localhost)(?::[0-9]{1,5})?$",
            RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);

        private static readonly string[] AllowedOrigins =
        {
            "https://bigcopilot.com",
            "https://www.bigcopilot.com"
        };

        private const string EndpointsJson =
            "[\"/health\",\"/save\",\"/refresh\",\"/pair/request\",\"/pair/status\",\"/write/uniforms\",\"/write/imports\",\"/write/schedule\",\"/write/hire\",\"/write/marketing\",\"/write/rent\",\"/write/wholesale\",\"/write/streetFoodRoute\",\"/write/undo\"]";

        private readonly int _port;
        private readonly SaveService _saves;
        private readonly HealthState _health;
        private readonly WriteService _writes;
        private readonly ApprovalService _approvals;
        public const int WorkRequestCapacity = 8;
        public const int ReadRequestCapacity = 4;
        private const int ReadWorkers = 2;
        private ListenerSession _session;
        private static int OutstandingWorkRequests;

        private sealed class ListenerSession
        {
            public HttpListener Listener;
            public Thread Acceptor;
            public readonly Thread[] Readers = new Thread[ReadWorkers];
            public readonly BlockingCollection<HttpListenerContext> ReadQueue = new BlockingCollection<HttpListenerContext>(ReadRequestCapacity);
            public readonly CancellationTokenSource Stop = new CancellationTokenSource();
            public volatile bool Running;
            public int WorkRequests;
            public int ReadRequests;
        }

        public LinkHttpServer(int port, SaveService saves, HealthState health, WriteService writes, ApprovalService approvals)
        {
            _approvals = approvals;
            _port = port;
            _saves = saves;
            _health = health;
            _writes = writes;
        }

        public int Port { get { return _port; } }

        public string Url
        {
            get { return "http://127.0.0.1:" + _port.ToString(CultureInfo.InvariantCulture) + "/"; }
        }

        public void Start()
        {
            if (_session != null && _session.Running) return;
            var session = new ListenerSession { Listener = new HttpListener() };
            session.Listener.Prefixes.Add(Url);
            session.Listener.Start();
            session.Running = true;
            _session = session;
            try
            {
                for (var i = 0; i < ReadWorkers; i++)
                {
                    session.Readers[i] = new Thread(() => ReadLoop(session)) { Name = "BigCopilotLink.Read", IsBackground = true };
                    session.Readers[i].Start();
                }
                session.Acceptor = new Thread(() => Loop(session)) { Name = "BigCopilotLink.Http", IsBackground = true };
                session.Acceptor.Start();
            }
            catch { Stop(); throw; }
        }

        public void Stop()
        {
            var session = _session;
            _session = null;
            if (session == null) return;
            session.Running = false;
            session.Stop.Cancel();
            session.ReadQueue.CompleteAdding();
            try { session.Listener.Stop(); session.Listener.Close(); }
            catch (Exception) { }
            if (session.Acceptor != null && session.Acceptor.IsAlive) session.Acceptor.Join(1000);
        }

        private static bool Admit(ref int count, int capacity)
        {
            while (true)
            {
                var current = Volatile.Read(ref count);
                if (current >= capacity) return false;
                if (Interlocked.CompareExchange(ref count, current + 1, current) == current) return true;
            }
        }

        private void Loop(ListenerSession session)
        {
            while (session.Running)
            {
                HttpListenerContext context;
                try { context = session.Listener.GetContext(); }
                catch (Exception) { break; }
                if (RefuseForeignHost(context)) continue;
                string method;
                try { method = context.Request.HttpMethod; }
                catch (Exception) { TryAbort(context); continue; }
                if (method == "OPTIONS")
                {
                    try { WritePreflight(context, ApplyCors(context.Request, context.Response)); }
                    catch (Exception) { TryAbort(context); }
                    continue;
                }
                var read = method == "GET" || method == "HEAD";
                if (read)
                {
                    if (!Admit(ref session.ReadRequests, ReadRequestCapacity)) { RejectBusy(context); continue; }
                    var queued = false;
                    try { queued = session.Running && session.ReadQueue.TryAdd(context); }
                    catch (InvalidOperationException) { }
                    finally
                    {
                        if (!queued) { Interlocked.Decrement(ref session.ReadRequests); TryAbort(context); }
                    }
                    continue;
                }
                if (!Admit(ref OutstandingWorkRequests, WorkRequestCapacity)) { RejectBusy(context); continue; }
                Interlocked.Increment(ref session.WorkRequests);
                var accepted = false;
                try
                {
                    accepted = ThreadPool.QueueUserWorkItem(_ => Process(context, session, false));
                }
                catch (Exception e)
                {
                    if (session.Running) LinkMod.LogWarn("could not queue a request: " + e.GetType().Name);
                }
                finally
                {
                    if (!accepted) { Interlocked.Decrement(ref session.WorkRequests); Interlocked.Decrement(ref OutstandingWorkRequests); TryAbort(context); }
                }
            }
        }

        private void ReadLoop(ListenerSession session)
        {
            foreach (var context in session.ReadQueue.GetConsumingEnumerable()) Process(context, session, true);
        }

        private void Process(HttpListenerContext context, ListenerSession session, bool read)
        {
            try
            {
                if (session.Running) Handle(context, session.Stop.Token);
                else TryAbort(context);
            }
            catch (Exception e)
            {
                if (session.Running) LinkMod.LogError("request failed: " + e);
                TryAbort(context);
            }
            finally
            {
                if (read) Interlocked.Decrement(ref session.ReadRequests);
                else { Interlocked.Decrement(ref session.WorkRequests); Interlocked.Decrement(ref OutstandingWorkRequests); }
            }
        }

        private static void RejectBusy(HttpListenerContext context)
        {
            try
            {
                var allowed = ApplyCors(context.Request, context.Response);
                var forbidden = !allowed && !string.IsNullOrEmpty(context.Request.Headers["Origin"]);
                context.Response.AddHeader("Retry-After", "1");
                if (context.Request.HttpMethod == "HEAD") WriteNoBody(context, forbidden ? 403 : 503);
                else WriteJson(context, forbidden ? 403 : 503, forbidden ? "{\"error\":\"origin_not_allowed\"}" : "{\"error\":\"busy\"}");
            }
            catch (Exception) { TryAbort(context); }
        }

        private void Handle(HttpListenerContext context, CancellationToken cancellation)
        {
            if (RefuseForeignHost(context)) return;

            var request = context.Request;
            var url = request.Url;
            var path = url == null ? "" : url.AbsolutePath.TrimEnd('/');
            var method = request.HttpMethod;

            var corsAllowed = ApplyCors(request, context.Response);

            if (method == "OPTIONS")
            {
                WritePreflight(context, corsAllowed);
                return;
            }

            if (!corsAllowed && !string.IsNullOrEmpty(request.Headers["Origin"]))
            {
                if (method == "HEAD") WriteNoBody(context, 403);
                else WriteJson(context, 403, "{\"error\":\"origin_not_allowed\"}");
                return;
            }

            if (method == "HEAD")
            {
                var known = path == "" || path == "/health" || path == "/save" || path == "/facts" || path == "/refresh" ||
                            path == "/pair/request" || path == "/pair/status" || WriteKind(path) != null;
                WriteNoBody(context, known ? 405 : 404);
                return;
            }

            switch (path)
            {
                case "":
                case "/health":
                    if (method != "GET") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    _health.MarkHealthPolled();
                    WriteJson(context, 200, HealthJson(_approvals.IsApproved(request)));
                    return;

                case "/facts":
                    if (method != "GET") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    var factsSnapshot = _saves.Current;
                    if (factsSnapshot.IsEmpty) { WriteJson(context, 503, "{\"error\":\"no_save_yet\"}"); return; }
                    if (request.QueryString["stamp"] != factsSnapshot.Stamp) { WriteJson(context, 409, "{\"error\":\"stamp_mismatch\"}"); return; }
                    WriteJson(context, 200, factsSnapshot.Facts);
                    return;

                case "/save":
                    if (method != "GET") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    HandleSave(context);
                    return;

                case "/refresh":
                    if (method != "POST") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    HandleRefresh(context, cancellation);
                    return;

                case "/pair/request":
                    if (method != "POST") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    var paired = _approvals.HandleRequest(request, cancellation);
                    WriteJson(context, paired.Status, paired.Json);
                    return;

                case "/pair/status":
                    if (method != "GET") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    var status = _approvals.HandleStatus(request);
                    WriteJson(context, status.Status, status.Json);
                    return;

                default:
                    var kind = WriteKind(path);
                    if (kind == null)
                    {
                        WriteJson(context, 404, "{\"error\":\"not_found\",\"endpoints\":" + EndpointsJson + "}");
                        return;
                    }
                    if (method != "POST") { WriteJson(context, 405, "{\"error\":\"method_not_allowed\"}"); return; }
                    var answer = _writes.Handle(request, kind, cancellation);
                    WriteJson(context, answer.Status, answer.Json);
                    return;
            }
        }

        private static string WriteKind(string path)
        {
            switch (path)
            {
                case "/write/uniforms": return "uniforms";
                case "/write/imports": return "imports";
                case "/write/schedule": return "schedule";
                case "/write/hire": return "hire";
                case "/write/marketing": return "marketing";
                case "/write/rent": return "rent";
                case "/write/wholesale": return "wholesale";
                case "/write/streetFoodRoute": return "streetFoodRoute";
                case "/write/undo": return "undo";
                default: return null;
            }
        }

        private static bool ApplyCors(HttpListenerRequest request, HttpListenerResponse response)
        {
            var origin = request.Headers["Origin"];
            if (string.IsNullOrEmpty(origin) || !IsAllowedOrigin(origin)) return false;

            response.AddHeader("Access-Control-Allow-Origin", origin);
            response.AddHeader("Vary", "Origin");
            response.AddHeader("Access-Control-Expose-Headers", ExposeHeaders);
            return true;
        }

        internal static bool IsAllowedOrigin(string origin)
        {
            for (var i = 0; i < AllowedOrigins.Length; i++)
            {
                if (string.Equals(origin, AllowedOrigins[i], StringComparison.OrdinalIgnoreCase)) return true;
            }
            return LoopbackOrigin.IsMatch(origin);
        }

        internal static bool IsAllowedHost(string host, int port)
        {
            if (string.IsNullOrEmpty(host)) return false;
            var value = host.Trim();
            var suffix = ":" + port.ToString(CultureInfo.InvariantCulture);
            return string.Equals(value, "127.0.0.1" + suffix, StringComparison.OrdinalIgnoreCase)
                || string.Equals(value, "localhost" + suffix, StringComparison.OrdinalIgnoreCase);
        }

        private bool RefuseForeignHost(HttpListenerContext context)
        {
            string host;
            string method;
            try
            {
                host = context.Request.Headers["Host"];
                method = context.Request.HttpMethod;
            }
            catch (Exception)
            {
                TryAbort(context);
                return true;
            }
            if (IsAllowedHost(host, _port)) return false;
            try
            {
                if (method == "HEAD") WriteNoBody(context, 403);
                else WriteJson(context, 403, "{\"error\":\"host_not_allowed\"}");
            }
            catch (Exception)
            {
                TryAbort(context);
            }
            return true;
        }

        private static void WritePreflight(HttpListenerContext context, bool corsAllowed)
        {
            var response = context.Response;
            if (corsAllowed)
            {
                response.AddHeader("Access-Control-Allow-Methods", "GET, POST, OPTIONS");
                response.AddHeader("Access-Control-Allow-Headers", "Authorization, Content-Type, If-None-Match");
                response.AddHeader("Access-Control-Max-Age", "600");

                var asked = context.Request.Headers["Access-Control-Request-Private-Network"];
                if (string.Equals(asked, "true", StringComparison.OrdinalIgnoreCase))
                    response.AddHeader("Access-Control-Allow-Private-Network", "true");
            }
            WriteNoBody(context, 204);
        }

        private string HealthJson(bool paired)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("ok", true);
            w.Prop("schemaVersion", LinkMod.SchemaVersion);
            w.Prop("modVersion", LinkMod.Version);
            w.Prop("source", "game");
            w.Prop("build", _health.Build);
            w.Prop("runningBuild", _health.RunningBuild);
            w.Prop("character", _health.Character);
            w.Prop("company", _health.Company);
            w.Prop("day", _health.Day);
            w.Prop("hour", _health.Hour);
            w.PropFloat("minute", _health.Minute);
            w.PropFloat("cash", _health.Cash);

            var snap = _saves.Current;
            w.Prop("stamp", snap.Stamp);
            w.Prop("busy", _saves.Busy);
            w.Prop("size", snap.IsEmpty ? 0 : snap.Bytes.Length);

            if (snap.RefreshedAtUtcIso == null) w.PropNull("refreshedAt");
            else w.Prop("refreshedAt", snap.RefreshedAtUtcIso);

            w.BeginArray("writes");
            foreach (var kind in WriteService.Kinds) w.Value(kind);
            if (StreetFoodSnapshot.RouteMethod() != null) w.Value("streetFoodRoute");
            w.EndArray();
            w.BeginArray("features");
            foreach (var feature in WriteService.Features) w.Value(feature);
            w.Value("building-facts.v1");
            if (StreetFoodSnapshot.RouteMethod() != null) w.Value("streetFood.routes");
            w.EndArray();
            w.Prop("paired", paired);
            w.EndObject();
            return w.ToString();
        }

        private void HandleSave(HttpListenerContext context)
        {
            var snap = _saves.Current;
            var stamp = snap.Stamp;
            var bytes = snap.Bytes;
            var day = snap.Day;

            if (snap.IsEmpty || bytes == null || bytes.Length == 0)
            {
                WriteJson(context, 503, "{\"error\":\"no_save_yet\"}");
                return;
            }

            var etag = "\"" + stamp + "\"";
            var response = context.Response;
            response.AddHeader("ETag", etag);
            response.AddHeader("X-Game-Link-Stamp", stamp);
            response.AddHeader("X-Game-Link-Day", day.ToString(CultureInfo.InvariantCulture));
            response.AddHeader("X-Game-Link-Character", snap.Character);
            response.AddHeader("Cache-Control", "no-store");

            var ifNoneMatch = context.Request.Headers["If-None-Match"];
            if (ifNoneMatch != null && ifNoneMatch.Trim() == etag)
            {
                WriteNoBody(context, 304);
                return;
            }

            response.StatusCode = 200;
            response.ContentType = "application/octet-stream";
            response.ContentLength64 = bytes.Length;
            response.OutputStream.Write(bytes, 0, bytes.Length);
            response.OutputStream.Close();
        }

        private void HandleRefresh(HttpListenerContext context, CancellationToken cancellation)
        {
            var stampBefore = _saves.Current.Stamp;
            var saves = _saves;

            RefreshResult result;
            try
            {
                var task = MainThreadDispatcher.RunOnMainThread(() => saves.TryStartRefresh("request"), cancellation);
                if (task.Wait(MainThreadWaitMs))
                {
                    result = task.Result;
                }
                else
                {
                    result = RefreshResult.Started();
                }
            }
            catch (Exception e)
            {
                if (e.GetBaseException() is DispatcherBusyException)
                { WriteJson(context, 503, "{\"error\":\"busy\"}"); return; }
                LinkMod.LogError("refresh request failed on the main thread: " + e);
                WriteJson(context, 503, "{\"error\":\"main_thread_unavailable\"}");
                return;
            }

            if (result.Outcome == RefreshOutcome.Throttled)
            {
                var w = new JsonWriter();
                w.BeginObject();
                w.Prop("error", "throttled");
                w.Prop("retryAfter", result.RetryAfterSeconds);
                w.EndObject();
                WriteJson(context, 429, w.ToString());
                return;
            }

            if (result.Outcome == RefreshOutcome.CannotSave)
            {
                var w = new JsonWriter();
                w.BeginObject();
                w.Prop("error", "cannot_save");
                w.Prop("reason", result.Reason);
                w.EndObject();
                WriteJson(context, 409, w.ToString());
                return;
            }

            var accepted = new JsonWriter();
            accepted.BeginObject();
            accepted.Prop("accepted", true);
            accepted.Prop("stamp", stampBefore);
            accepted.EndObject();
            WriteJson(context, 202, accepted.ToString());
        }

        private static void WriteJson(HttpListenerContext context, int status, string json)
        {
            var bytes = Encoding.UTF8.GetBytes(json);
            var response = context.Response;
            response.StatusCode = status;
            response.ContentType = "application/json";
            response.ContentEncoding = Encoding.UTF8;
            if (status == 503 && json == "{\"error\":\"busy\"}") response.AddHeader("Retry-After", "1");
            response.AddHeader("Cache-Control", "no-store");
            response.ContentLength64 = bytes.Length;
            response.OutputStream.Write(bytes, 0, bytes.Length);
            response.OutputStream.Close();
        }

        private static void WriteNoBody(HttpListenerContext context, int status)
        {
            var response = context.Response;
            response.StatusCode = status;
            response.ContentLength64 = 0;
            response.OutputStream.Close();
        }

        private static void TryAbort(HttpListenerContext context)
        {
            try
            {
                context.Response.Abort();
            }
            catch (Exception)
            {
                // Best effort.
            }
        }
    }
}
