using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Net;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace BigCopilotLink
{
    public struct WriteAnswer
    {
        public readonly int Status;
        public readonly string Json;

        public WriteAnswer(int status, string json)
        {
            Status = status;
            Json = json;
        }

        public static WriteAnswer Error(int status, string error)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("error", error);
            w.EndObject();
            return new WriteAnswer(status, w.ToString());
        }

        public static WriteAnswer BadRequest(string detail)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("error", "bad_request");
            w.Prop("detail", detail);
            w.EndObject();
            return new WriteAnswer(400, w.ToString());
        }
    }

    public struct WireAddress
    {
        public readonly string Street;
        public readonly int Number;

        public WireAddress(string street, int number)
        {
            Street = street;
            Number = number;
        }

        public bool Is(string street, int number)
        {
            return string.Equals(Street, street, StringComparison.Ordinal) && Number == number;
        }
    }

    public sealed class WriteService
    {
        public static readonly string[] Kinds = { "uniforms", "imports", "schedule", "hire", "marketing", "rent", "wholesale" };

        public static readonly string[] Features = { "hire.reschedule", "hire.undo", "rent.undo", "wholesale.undo", "wholesale.edit" };

        private const int MaxBodyBytes = 256 * 1024;

        private const int MaxHireBodyBytes = 2 * 1024 * 1024;

        private const int BusyWaitMs = 3000;

        private const int BusyRetryMs = 100;

        private readonly SaveService _saves;
        private readonly ApprovalService _approvals;

        internal UniformWrite.UndoState UniformUndo;
        internal ImportWrite.UndoState ImportUndo;
        internal ScheduleWrite.UndoState ScheduleUndo;
        internal HireWrite.UndoState HireUndo;
        internal MarketingWrite.UndoState MarketingUndo;
        internal RentWrite.UndoState RentUndo;
        internal WholesaleWrite.UndoState WholesaleUndo;
        internal string CurrentStamp { get { return _saves.Current.Stamp; } }

        public WriteService(SaveService saves, ApprovalService approvals)
        {
            _saves = saves;
            _approvals = approvals;
        }

        public void Clear()
        {
            UniformUndo = null;
            ImportUndo = null;
            ScheduleUndo = null;
            HireUndo = null;
            MarketingUndo = null;
            RentUndo = null;
            WholesaleUndo = null;
        }

        public WriteAnswer Handle(HttpListenerRequest request, string kind, CancellationToken cancellation = default(CancellationToken))
        {
            if (!_approvals.IsApproved(request)) return WriteAnswer.Error(401, "not_paired");

            string text;
            var limit = kind == "hire" ? MaxHireBodyBytes : MaxBodyBytes;
            if (!TryReadBody(request, limit, out text)) return WriteAnswer.Error(413, "too_large");

            Func<WriteService, bool, WriteAnswer> job;
            bool dryRun;
            try
            {
                if (text == null) throw new BadRequestException("the body is not UTF-8");
                var root = JsonReader.Obj(JsonReader.Parse(text), "body");
                dryRun = JsonReader.Bool(root, "dryRun", "body", false);
                job = kind == "streetFoodRoute"
                    ? RouteJob(root, text) : Prepare(kind, root);
            }
            catch (BadRequestException e)
            {
                return WriteAnswer.BadRequest(e.Message);
            }

            return RunOnMainThread(job, dryRun, cancellation);
        }

        private static Func<WriteService, bool, WriteAnswer> RouteJob(Dictionary<string, object> root, string text)
        {
            var req = StreetFoodRouteWrite.Parse(root, text);
            return (ws, dry) => StreetFoodRouteWrite.Run(ws, req, dry);
        }

        private static Func<WriteService, bool, WriteAnswer> Prepare(string kind, Dictionary<string, object> root)
        {
            switch (kind)
            {
                case "uniforms":
                {
                    var req = UniformWrite.Parse(root);
                    return (ws, dryRun) => UniformWrite.Run(ws, req, dryRun);
                }
                case "imports":
                {
                    var req = ImportWrite.Parse(root);
                    return (ws, dryRun) => ImportWrite.Run(ws, req, dryRun);
                }
                case "schedule":
                {
                    var req = ScheduleWrite.Parse(root);
                    return (ws, dryRun) => ScheduleWrite.Run(ws, req, dryRun);
                }
                case "hire":
                {
                    var req = HireWrite.Parse(root);
                    return (ws, dryRun) => HireWrite.Run(ws, req, dryRun);
                }
                case "marketing":
                {
                    var req = MarketingWrite.Parse(root);
                    return (ws, dryRun) => MarketingWrite.Run(ws, req, dryRun);
                }
                case "rent":
                {
                    var req = RentWrite.Parse(root);
                    return (ws, dryRun) => RentWrite.Run(ws, req, dryRun);
                }
                case "wholesale":
                {
                    var req = WholesaleWrite.Parse(root);
                    return (ws, dryRun) => WholesaleWrite.Run(ws, req, dryRun);
                }
                default:
                {
                    var target = JsonReader.Str(root, "kind", "body", true);
                    if (Array.IndexOf(Kinds, target) < 0)
                        throw new BadRequestException("body.kind must be one of uniforms, imports, schedule, hire, marketing, rent, wholesale (each undoable)");
                    return (ws, dryRun) => ws.Undo(target, dryRun);
                }
            }
        }

        internal static bool TryReadBody(HttpListenerRequest request, int maxBytes, out string text)
        {
            text = null;
            if (request.ContentLength64 > maxBytes) return false;

            var buffer = new MemoryStream();
            var chunk = new byte[8192];
            var input = request.InputStream;
            int read;
            while ((read = input.Read(chunk, 0, chunk.Length)) > 0)
            {
                buffer.Write(chunk, 0, read);
                if (buffer.Length > maxBytes) return false;
            }

            try
            {
                text = new UTF8Encoding(false, true).GetString(buffer.GetBuffer(), 0, (int)buffer.Length);
                if (text.Length > 0 && text[0] == '﻿') text = text.Substring(1);
            }
            catch (ArgumentException)
            {
                text = null;
            }
            return true;
        }

        private WriteAnswer RunOnMainThread(Func<WriteService, bool, WriteAnswer> job, bool dryRun, CancellationToken cancellation)
        {
            var clock = System.Diagnostics.Stopwatch.StartNew();
            while (true)
            {
                var box = new JobBox(this, job, dryRun);
                Task<WriteAnswer?> task;
                bool done;
                try
                {
                    task = MainThreadDispatcher.RunOnMainThread<WriteAnswer?>(box.Run, cancellation);
                    var left = BusyWaitMs - (int)clock.ElapsedMilliseconds;
                    done = task.Wait(left > 0 ? left : 0);
                    if (!done)
                    {
                        if (box.TryWithdraw()) return WriteAnswer.Error(503, "busy");
                        task.Wait();
                    }
                }
                catch (Exception e)
                {
                    box.TryWithdraw();
                    if (e.GetBaseException() is DispatcherBusyException) return WriteAnswer.Error(503, "busy");
                    LinkMod.LogWarn("a write could not reach the main thread: " + e.GetType().Name);
                    return WriteAnswer.Error(503, "main_thread_unavailable");
                }

                var answer = task.Result;
                if (answer.HasValue) return answer.Value;

                if (clock.ElapsedMilliseconds + BusyRetryMs >= BusyWaitMs) return WriteAnswer.Error(503, "busy");
                Thread.Sleep(BusyRetryMs);
            }
        }

        private sealed class JobBox
        {
            private const int Pending = 0, Running = 1, Withdrawn = 2;

            private readonly WriteService _owner;
            private readonly Func<WriteService, bool, WriteAnswer> _job;
            private readonly bool _dryRun;
            private int _state;

            public JobBox(WriteService owner, Func<WriteService, bool, WriteAnswer> job, bool dryRun)
            {
                _owner = owner;
                _job = job;
                _dryRun = dryRun;
            }

            public bool TryWithdraw()
            {
                return Interlocked.CompareExchange(ref _state, Withdrawn, Pending) == Pending;
            }

            public WriteAnswer? Run()
            {
                if (Interlocked.CompareExchange(ref _state, Running, Pending) != Pending) return null;
                return _owner.Gate(_job, _dryRun);
            }
        }

        private WriteAnswer? Gate(Func<WriteService, bool, WriteAnswer> job, bool dryRun)
        {
            if (_saves.Busy) return null;
            if (SaveGameManager.Current == null) return CannotWrite("other");
            if (!dryRun)
            {
                if (SaveGameManager.SavingGameInProgress) return CannotWrite("saving");
                if (!SaveService.CanSaveNow()) return CannotWrite(SaveService.RefusalReason());
            }

            try
            {
                return job(this, dryRun);
            }
            catch (Exception e)
            {
                LinkMod.LogError("a write failed on the main thread: " + e);
                return CannotWrite("other");
            }
        }

        internal static WriteAnswer CannotWrite(string reason)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("error", "cannot_write");
            w.Prop("reason", reason);
            w.EndObject();
            return new WriteAnswer(409, w.ToString());
        }

        private WriteAnswer Undo(string kind, bool dryRun)
        {
            switch (kind)
            {
                case "uniforms":
                    if (UniformUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return UniformWrite.Undo(this, UniformUndo, dryRun);
                case "imports":
                    if (ImportUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return ImportWrite.Undo(this, ImportUndo, dryRun);
                case "hire":
                    if (HireUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return HireWrite.Undo(this, HireUndo, dryRun);
                case "marketing":
                    if (MarketingUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return MarketingWrite.Undo(this, MarketingUndo, dryRun);
                case "rent":
                    if (RentUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return RentWrite.Undo(this, RentUndo, dryRun);
                case "wholesale":
                    if (WholesaleUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return WholesaleWrite.Undo(this, WholesaleUndo, dryRun);
                default:
                    if (ScheduleUndo == null) return WriteAnswer.Error(409, "nothing_to_undo");
                    return ScheduleWrite.Undo(this, ScheduleUndo, dryRun);
            }
        }

        internal string Applied(string notificationKey, string business)
        {
            return Applied(notificationKey, new Dictionary<string, string> { { "business", business ?? "" } });
        }

        internal string Applied(string notificationKey, Dictionary<string, string> data)
        {
            try
            {
                SaveGameManager.MarkChange();
            }
            catch (Exception e)
            {
                LinkMod.LogError("MarkChange after a write failed: " + e.Message);
            }

            Notify(notificationKey, data);
            return RefreshAfterWrite();
        }

        internal string RefreshAfterWrite()
        {
            var stamp = _saves.Current.Stamp;
            var saves = _saves;
            MainThreadDispatcher.EnqueueInternal(InternalWork.PostWriteRefresh, delegate { saves.TryStartRefreshAfterWrite(); }, MainThreadDispatcher.Session);
            return stamp;
        }

        internal static void Notify(string key, string argument, string value)
        {
            Notify(key, new Dictionary<string, string> { { argument, value ?? "" } });
        }

        internal static void Notify(string key, Dictionary<string, string> data)
        {
            try
            {
                global::UI.Notification.Notifications.Show(
                    global::UI.Notification.NotificationType.Success, key, data, 5f, null, null, true, false);
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("could not show a notification: " + e.Message);
            }
        }

        internal static WireAddress ParseAddress(Dictionary<string, object> obj, string key, string path)
        {
            var address = JsonReader.Obj(JsonReader.Get(obj, key), path + "." + key);
            var street = JsonReader.Str(address, "street", path + "." + key, true);
            var number = JsonReader.Num(address, "number", path + "." + key);
            if (!JsonReader.IsWhole(number, int.MinValue, int.MaxValue))
                throw new BadRequestException(path + "." + key + ".number must be a whole number");
            return new WireAddress(street, (int)number);
        }

        internal static BuildingRegistration FindRegistration(WireAddress address)
        {
            var instance = SaveGameManager.Current;
            if (instance == null || instance.BuildingRegistrations == null) return null;
            var list = instance.BuildingRegistrations;
            for (var i = 0; i < list.Count; i++)
            {
                var r = list[i];
                if (r != null && address.Is(r.StreetName, r.StreetNumber)) return r;
            }
            return null;
        }

        internal static BuildingRegistration FindRegistration(Address address)
        {
            if (address == null) return null;
            return FindRegistration(new WireAddress(address.streetName, address.streetNumber));
        }

        internal static Address GameAddress(BuildingRegistration registration)
        {
            return new Address(registration.StreetName, registration.StreetNumber);
        }

        internal static void WriteAddress(JsonWriter w, string key, string street, int number)
        {
            w.BeginObject(key);
            w.Prop("street", street);
            w.Prop("number", number);
            w.EndObject();
        }

        internal static void WriteAddress(JsonWriter w, string key, Address address)
        {
            if (address == null || string.IsNullOrEmpty(address.streetName))
            {
                w.PropNull(key);
                return;
            }
            WriteAddress(w, key, address.streetName, address.streetNumber);
        }

        internal static bool SameAddress(Address a, Address b)
        {
            var aEmpty = a == null || string.IsNullOrEmpty(a.streetName);
            var bEmpty = b == null || string.IsNullOrEmpty(b.streetName);
            if (aEmpty || bEmpty) return aEmpty && bEmpty;
            return string.Equals(a.streetName, b.streetName, StringComparison.Ordinal) && a.streetNumber == b.streetNumber;
        }

        internal static string Count(int n, string one, string many)
        {
            return n.ToString(CultureInfo.InvariantCulture) + " " + (n == 1 ? one : many);
        }

        private static readonly FieldInfo PlanUiCurrent = typeof(global::UI.Smartphone.Apps.BizMan.PurchasingAgent.PurchasingAgentPlanUI)
            .GetField("_currentImportPartnership", BindingFlags.Instance | BindingFlags.NonPublic);

        private static readonly FieldInfo ScheduleAutoFillers = typeof(global::UI.Smartphone.Apps.BizMan.Schedule.BizManSchedule)
            .GetField("_activeAutoFillers", BindingFlags.Instance | BindingFlags.NonPublic);

        private static global::UI.Smartphone.FullMenu FullMenu()
        {
            var uis = global::UI.UIs.Instance;
            return uis != null ? uis.fullMenu : null;
        }

        internal static bool ScheduleScreenOpenOn(BuildingRegistration registration)
        {
            var menu = FullMenu();
            var screen = menu != null ? menu.schedule : null;
            if (screen == null) return false;

            if (screen.isActiveAndEnabled)
            {
                var business = global::UI.Smartphone.Apps.BizMan.Schedule.ScheduleHelper.Business;
                if (business != null && ReferenceEquals(business.buildingRegistration, registration)) return true;
            }

            if (ScheduleAutoFillers != null)
            {
                var fillers = ScheduleAutoFillers.GetValue(screen) as System.Collections.IEnumerable;
                if (fillers != null)
                {
                    foreach (var f in fillers)
                    {
                        var filler = f as global::Buildings.Schedule.ScheduleAutoFiller;
                        if (filler != null && ReferenceEquals(filler.Registration, registration)) return true;
                    }
                }
            }
            return false;
        }

        private static global::UI.Smartphone.Apps.BizMan.PurchasingAgentsPlanList PlanList()
        {
            var menu = FullMenu();
            if (menu == null || menu.bizMan == null || menu.bizMan.business == null) return null;
            return menu.bizMan.business.purchasingAgentsPlanList;
        }

        internal static bool PlanScreenOpenOn(Entities.ImportPartnership contract)
        {
            var list = PlanList();
            var ui = list != null ? list.purchasingAgentPlanUISettings : null;
            if (ui == null || !ui.gameObject.activeInHierarchy || PlanUiCurrent == null) return false;
            return ReferenceEquals(PlanUiCurrent.GetValue(ui), contract);
        }

        internal static bool MyEmployeesOpen()
        {
            var menu = FullMenu();
            var app = menu != null ? menu.myEmployees : null;
            return app != null && app.isActiveAndEnabled;
        }

        internal static bool PlanListOpen()
        {
            var list = PlanList();
            return list != null && list.gameObject.activeInHierarchy;
        }
    }
}
