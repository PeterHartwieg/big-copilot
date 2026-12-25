using System;
using System.Globalization;
using System.Threading;
using System.Threading.Tasks;
using BAModAPI;
using BigAmbitions.Mods;
using UnityEngine;

[assembly: RegisterModClass(typeof(BigCopilotLink.LinkMod))]

namespace BigCopilotLink
{
    [ModEntryOnCityLoad]
    public class LinkMod : IModBigAmbitions
    {
        public const string Version = "0.8.3";

        /// <summary>
        /// docs/game-link-api.md. Bump when a client must refuse a mod that does
        /// not speak the new contract. runningBuild on /health is optional, so
        /// schema 5 stays: an older page ignores the field, and a newer page
        /// treats a mod that omits it as an unknown running build. The 0.8.3
        /// defence-in-depth host allowlist adds no field, so schema 5 stays for
        /// that too (see LinkHttpServer for runtime host rejection).
        /// </summary>
        public const int SchemaVersion = 5;

        private static readonly int[] Ports = { 8322, 8323, 8324, 8325 };

        private static readonly string[] PortChoices =
        {
            "bigcopilotlink_port_8322", "bigcopilotlink_port_8323",
            "bigcopilotlink_port_8324", "bigcopilotlink_port_8325"
        };

        private const float PumpSeconds = 1f;

        private static IModLogger _logger;
        private static int _mainThreadId;
        private static volatile bool _quitting;

        private ModContext _context;
        private MainThreadDispatcher _dispatcher;
        private HealthState _health;
        private SaveService _saves;
        private ApprovalService _approvals;
        private WriteService _writes;
        private LinkHttpServer _http;

        private volatile bool _enabled = true;
        private volatile bool _hourly = true;
        private volatile bool _onBuildingLoad = false;
        private volatile int _portIndex;

        public string[] RelativeAssetBundlePaths => Array.Empty<string>();

        public Task OnLoadAsync(ModContext context)
        {
            _context = context;
            _logger = context != null ? context.Logger : null;
            _mainThreadId = Thread.CurrentThread.ManagedThreadId;

            _health = new HealthState();
            _saves = new SaveService();
            _approvals = new ApprovalService();
            _writes = new WriteService(_saves, _approvals);

            _quitting = false;
            Application.quitting += OnQuitting;
            _dispatcher = MainThreadDispatcher.Install();
            _dispatcher.StartInterval(PumpSeconds, Pump);
            _dispatcher.StartEachFrame(Frame);

            RegisterOptions(context);
            StartListener();

            return Task.CompletedTask;
        }

        public Task OnUnloadAsync()
        {
            Application.quitting -= OnQuitting;
            StopListener();

            if (_context != null)
            {
                try
                {
                    OptionsService.RemoveModOptions(_context.ModId);
                }
                catch (Exception e)
                {
                    LogError("could not unregister the options panel: " + e.Message);
                }
            }

            if (_dispatcher != null)
            {
                _dispatcher.Uninstall();
                _dispatcher = null;
            }

            if (_approvals != null)
            {
                _approvals.Clear();
                _approvals = null;
            }

            if (_writes != null)
            {
                _writes.Clear();
                _writes = null;
            }

            if (_saves != null)
            {
                _saves.Clear();
                _saves = null;
            }
            _health = null;

            LogInfo("stopped.");
            _logger = null;
            _context = null;
            return Task.CompletedTask;
        }

        private static void OnQuitting()
        {
            _quitting = true;
        }

        private void Frame()
        {
            if (_quitting || _http == null) return;
            _saves.FrameOnMainThread(_health.Attached, _onBuildingLoad);
        }

        private void Pump()
        {
            if (_quitting) return;
            _health.RefreshOnMainThread();
            if (_approvals != null) _approvals.PumpOnMainThread();
            if (_http == null) return;
            _saves.PumpOnMainThread(_health.Attached, _hourly);
        }

        private void StartListener()
        {
            if (_http != null) return;
            if (!_enabled)
            {
                LogInfo("switched off in the options; not listening.");
                return;
            }

            var port = Ports[ClampPortIndex(_portIndex)];
            var server = new LinkHttpServer(port, _saves, _health, _writes, _approvals);
            try
            {
                server.Start();
            }
            catch (Exception e)
            {
                LogError("could not listen on port " + port.ToString(CultureInfo.InvariantCulture) +
                         " (" + e.Message + "); the link is idle. Pick another port in the mod's options.");
                return;
            }

            _http = server;
            LogInfo("serving the game to Big Copilot on " + server.Url);
        }

        private void StopListener()
        {
            if (_http == null) return;
            _http.Stop();
            _http = null;
        }

        private void RestartListener()
        {
            StopListener();
            StartListener();
        }

        private static int ClampPortIndex(int index)
        {
            if (index < 0) return 0;
            if (index >= Ports.Length) return Ports.Length - 1;
            return index;
        }

        private void RegisterOptions(ModContext context)
        {
            if (context == null) return;

            var options = new ModOptions()
                .AddHeader("bigcopilotlink_options_header")
                .AddToggle("enabled", "bigcopilotlink_enabled_label", _enabled, OnEnabledChanged)
                .AddDropdown("port", "bigcopilotlink_port_label", PortChoices, ClampPortIndex(_portIndex), OnPortChanged)
                .AddToggle("onbuilding", "bigcopilotlink_onbuilding_label", _onBuildingLoad, OnBuildingLoadChanged)
                .AddToggle("hourly", "bigcopilotlink_hourly_label", _hourly, OnHourlyChanged)
                .AddSplitter()
                .AddButton("bigcopilotlink_copy_label", CopyAddress)
                .AddButton("bigcopilotlink_forget_label", ForgetBrowsers);

            try
            {
                OptionsService.Register(context.ModId, options);
            }
            catch (Exception e)
            {
                LogError("could not register the options panel: " + e.Message);
            }
        }

        private void OnEnabledChanged(bool value)
        {
            _enabled = value;
            MainThreadDispatcher.EnqueueInternal(InternalWork.ListenerRestart, RestartListener, MainThreadDispatcher.Session);
        }

        private void OnPortChanged(int index)
        {
            _portIndex = ClampPortIndex(index);
            MainThreadDispatcher.EnqueueInternal(InternalWork.ListenerRestart, RestartListener, MainThreadDispatcher.Session);
        }

        private void OnBuildingLoadChanged(bool value)
        {
            _onBuildingLoad = value;
        }

        private void OnHourlyChanged(bool value)
        {
            _hourly = value;
        }

        private void CopyAddress()
        {
            var url = "http://127.0.0.1:" +
                      Ports[ClampPortIndex(_portIndex)].ToString(CultureInfo.InvariantCulture) + "/";
            GUIUtility.systemCopyBuffer = url;
            LogInfo("copied " + url + " to the clipboard.");
        }

        private void ForgetBrowsers()
        {
            var approvals = _approvals;
            if (approvals == null) return;
            var count = approvals.ForgetAll();
            WriteService.Notify("bigcopilotlink_forget_notification", "count", count.ToString(CultureInfo.InvariantCulture));
            LogInfo("forgot " + count.ToString(CultureInfo.InvariantCulture) + " approved browser(s).");
        }

        internal static void LogInfo(string message) { Emit(0, message); }
        internal static void LogWarn(string message) { Emit(1, message); }
        internal static void LogError(string message) { Emit(2, message); }

        private static void Emit(int level, string message)
        {
            var text = "[BigCopilotLink] " + message;
            var logger = _logger;
            if (logger != null && Thread.CurrentThread.ManagedThreadId == _mainThreadId)
            {
                if (level == 0) logger.Info(text);
                else if (level == 1) logger.Warn(text);
                else logger.Error(text);
                return;
            }

            if (level == 2) Debug.LogError(text);
            else Debug.Log(text);
        }
    }
}
