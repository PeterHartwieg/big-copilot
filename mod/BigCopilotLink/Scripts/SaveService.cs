using System;
using System.Globalization;
using System.IO;
using System.Threading;

namespace BigCopilotLink
{
    public enum RefreshOutcome
    {
        Started,
        Throttled,
        CannotSave
    }

    public struct RefreshResult
    {
        public readonly RefreshOutcome Outcome;

        public readonly int RetryAfterSeconds;

        public readonly string Reason;

        public readonly bool Attempted;

        private RefreshResult(RefreshOutcome outcome, int retryAfterSeconds, string reason, bool attempted)
        {
            Outcome = outcome;
            RetryAfterSeconds = retryAfterSeconds;
            Reason = reason;
            Attempted = attempted;
        }

        public static RefreshResult Started()
        {
            return new RefreshResult(RefreshOutcome.Started, 0, null, false);
        }

        public static RefreshResult Throttled(int retryAfterSeconds)
        {
            return new RefreshResult(RefreshOutcome.Throttled, retryAfterSeconds, null, false);
        }

        public static RefreshResult CannotSave(string reason)
        {
            return new RefreshResult(RefreshOutcome.CannotSave, 0, reason, false);
        }

        public static RefreshResult Failed()
        {
            return new RefreshResult(RefreshOutcome.CannotSave, 0, "other", true);
        }
    }

    public sealed class Snapshot
    {
        public static readonly Snapshot None = new Snapshot(Array.Empty<byte>(), "", 0, null);

        public readonly byte[] Bytes;

        public readonly string Stamp;

        public readonly int Day;

        public readonly string RefreshedAtUtcIso;

        public readonly string Facts;
        public readonly string Character;

        public Snapshot(byte[] bytes, string stamp, int day, string refreshedAtUtcIso, string facts = null, string character = null)
        {
            Bytes = bytes;
            Facts = facts;
            Character = character ?? "";
            Stamp = stamp;
            Day = day;
            RefreshedAtUtcIso = refreshedAtUtcIso;
        }

        public bool IsEmpty { get { return Stamp.Length == 0; } }
    }

    public sealed class SaveService
    {
        private const int ThrottleSeconds = 15;

        private const int RequestThrottleSeconds = 3;

        private const int FloorMinutes = 5;

        private const int FirstRefreshSeconds = 5;

        private static readonly DateTime UnixEpoch = new DateTime(1970, 1, 1, 0, 0, 0, DateTimeKind.Utc);

        private volatile Snapshot _current = Snapshot.None;
        private volatile bool _busy;
        private volatile bool _cleared;
        private int _dispatcherSession;

        private readonly DateTime _loadedAtUtc = DateTime.UtcNow;
        private DateTime _lastRefreshStarted = DateTime.MinValue;
        private long _lastStampSeconds;
        private int _lastHourSeen = -1;
        private bool _lastSavingInProgress;
        private bool _lastHadChanges;
        private bool _pendingAfterAttach;
        private bool _firstRefreshTriggered;
        private int _backgroundFailures;
        private bool _backgroundSerialize = true;
        private int _fallbackRuns;
        private bool _reprobing;
        private const int BackgroundFailuresBeforeFallback = 2;
        private const int FallbackRunsBeforeReprobe = 10;
        private bool _retryPending;
        private volatile int _lastRawLength;

        public Snapshot Current { get { return _current; } }

        public bool Busy { get { return _busy; } }

        public void Clear()
        {
            _cleared = true;
            _current = Snapshot.None;
            _busy = false;
        }

        private bool _lastInside;
        private bool _insideKnown;

        public void FrameOnMainThread(bool attached, bool onBuildingLoad)
        {
            var inside = global::BuildingManager.IsInsideBuilding;
            var flipped = _insideKnown && inside != _lastInside;
            _lastInside = inside;
            _insideKnown = true;

            if (!flipped || !onBuildingLoad) return;
            if (!attached)
            {
                _pendingAfterAttach = true;
                return;
            }
            var result = TryStartRefresh(inside ? "enter" : "leave", true);
            if (result.Outcome != RefreshOutcome.Started && !result.Attempted) _pendingAfterAttach = true;
        }

        public void PumpOnMainThread(bool attached, bool hourly)
        {
            var now = DateTime.UtcNow;

            var hourChanged = false;
            if (SaveGameManager.Current != null)
            {
                var hour = TimeHelper.CurrentHour;
                hourChanged = _lastHourSeen >= 0 && hour != _lastHourSeen;
                _lastHourSeen = hour;
            }

            // A completed game save shows as either edge: SavingGameInProgress
            // falling, or HasChangesSinceLastSave falling (Save() clears it last;
            // SerializeBinaryData, which the game's helper calls, does not touch it:
            // its IL calls only File, GZipStream, the Odin serializer and Debug).
            // Sampling once a second can miss the first on a fast save; the second
            // stays down until the game marks another change. The two edges of one
            // save can land on different ticks; the second then asks for a refresh
            // the throttle refuses, and the pending retry runs it when the window
            // lifts. One spare serialization per save is the price of never
            // dropping a real second save that close behind.
            var saving = SaveGameManager.SavingGameInProgress;
            bool hasChanges;
            try
            {
                hasChanges = SaveGameManager.HasChangesSinceLastSave();
            }
            catch (NullReferenceException)
            {
                hasChanges = _lastHadChanges;
            }
            var gameSaveCompleted = (_lastSavingInProgress && !saving) || (_lastHadChanges && !hasChanges);
            _lastSavingInProgress = saving;
            _lastHadChanges = hasChanges;

            var firstDue = !_firstRefreshTriggered &&
                           (now - _loadedAtUtc).TotalSeconds >= FirstRefreshSeconds;
            var floorDue = _firstRefreshTriggered &&
                           (now - _lastRefreshStarted).TotalMinutes >= FloorMinutes;

            string trigger = null;
            if (firstDue) trigger = "first";
            else if (hourly && hourChanged) trigger = "hour";
            else if (gameSaveCompleted) trigger = "game-save";
            else if (floorDue) trigger = "floor";

            if (trigger != null) _firstRefreshTriggered = true;

            if (!attached)
            {
                if (trigger != null) _pendingAfterAttach = true;
                return;
            }

            if (trigger == null)
            {
                if (_retryPending) trigger = "retry";
                else if (_pendingAfterAttach) trigger = "attach";
                else return;
            }

            var result = TryStartRefresh(trigger);
            if (result.Outcome != RefreshOutcome.Started && !result.Attempted && trigger != "retry") _pendingAfterAttach = true;
        }

        public RefreshResult TryStartRefresh(string trigger)
        {
            return TryStartRefresh(trigger, false);
        }

        public RefreshResult TryStartRefresh(string trigger, bool pastWindow)
        {
            return TryStartRefresh(trigger, pastWindow, pastWindow);
        }

        public RefreshResult TryStartRefreshAfterWrite()
        {
            var result = TryStartRefresh("write", true, false);
            if (result.Outcome != RefreshOutcome.Started && !result.Attempted) _pendingAfterAttach = true;
            return result;
        }

        private RefreshResult TryStartRefresh(string trigger, bool pastWindow, bool onMainThread)
        {
            var sinceLast = (DateTime.UtcNow - _lastRefreshStarted).TotalSeconds;
            var window = trigger == "request" && _backgroundSerialize ? RequestThrottleSeconds : ThrottleSeconds;
            if (_busy || (!pastWindow && sinceLast < window))
            {
                var remaining = window - sinceLast;
                var retryAfter = remaining > 0 ? (int)Math.Ceiling(remaining) : 1;
                return RefreshResult.Throttled(retryAfter < 1 ? 1 : retryAfter);
            }

            if (SaveGameManager.SavingGameInProgress) return RefreshResult.CannotSave("saving");
            if (!CanSaveNow()) return RefreshResult.CannotSave(RefusalReason());

            var instance = SaveGameManager.Current;
            if (instance == null) return RefreshResult.CannotSave("other");

            var day = TimeHelper.CurrentDay;
            var hour = TimeHelper.CurrentHour;

            string facts, companionDigest;
            try
            {
                facts = BuildingFacts.Capture(instance);
                instance = CompanionSnapshots.CaptureWithDigest(instance, out companionDigest);
            }
            catch (Exception e) { return FailedStart("capturing building facts failed: " + e.Message, trigger == "retry"); }
            var character = instance.characterId;
            _dispatcherSession = MainThreadDispatcher.Session;
            _busy = true;
            _lastRefreshStarted = DateTime.UtcNow;
            var wasRetry = trigger == "retry";
            _retryPending = false;
            _pendingAfterAttach = false;

            if (_backgroundSerialize && !onMainThread)
            {
                try
                {
                    var worker = new Thread(delegate () { SerializeAndCompressOnWorkerThread(instance, day, hour, trigger, facts, character, companionDigest); });
                    worker.Name = "BigCopilotLink.Serialize";
                    worker.IsBackground = true;
                    worker.Priority = ThreadPriority.BelowNormal;
                    worker.Start();
                }
                catch (Exception e)
                {
                    return FailedStart("could not start the serialize thread (" + trigger + "): " + e, wasRetry);
                }
                return RefreshResult.Started();
            }

            byte[] raw;
            var clock = System.Diagnostics.Stopwatch.StartNew();
            try
            {
                raw = SerializeToBytes(instance);
            }
            catch (Exception e)
            {
                return FailedStart("serializing the game failed on the main thread (" + trigger + "): " + e, wasRetry);
            }

            var fallbackRun = !_backgroundSerialize && !onMainThread;
            try
            {
                LinkMod.LogInfo("serialized in " + clock.ElapsedMilliseconds.ToString(CultureInfo.InvariantCulture) + " ms on the main thread (" + trigger + ")");
                var compressor = new Thread(delegate () { CompressAndPublishOnWorkerThread(raw, day, hour, false, fallbackRun, wasRetry, facts, character, companionDigest); });
                compressor.Name = "BigCopilotLink.Compress";
                compressor.IsBackground = true;
                compressor.Priority = ThreadPriority.BelowNormal;
                compressor.Start();
            }
            catch (Exception e)
            {
                return FailedStart("could not start the compress thread (" + trigger + "): " + e, wasRetry);
            }
            return RefreshResult.Started();
        }

        private RefreshResult FailedStart(string message, bool wasRetry)
        {
            _busy = false;
            _retryPending = !wasRetry;
            LinkMod.LogError(message);
            return RefreshResult.Failed();
        }

        private static readonly System.Reflection.MethodInfo CanSaveMethod =
            typeof(SaveGameManager).GetMethod("CanSave",
                System.Reflection.BindingFlags.Static | System.Reflection.BindingFlags.NonPublic |
                System.Reflection.BindingFlags.Public);

        internal static bool CanSaveNow()
        {
            if (CanSaveMethod != null)
            {
                try
                {
                    return (bool)CanSaveMethod.Invoke(null, null);
                }
                catch (Exception e)
                {
                    LinkMod.LogWarn("CanSave() could not be called (" + e.Message + "); using the public checks.");
                }
            }
            return !global::UI.InteriorDesigner.InteriorDesignerUI.IsOpen
                && !global::BigAmbitions.PlacementSystem.PlacementSystem.IsInPlacementMode
                && !global::CasinoBoatManager.IsOnCasinoBoat
                && !global::PlayerActivity.PlayerActivityUI.IsPanelOpen;
        }

        internal static string RefusalReason()
        {
            if (global::UI.InteriorDesigner.InteriorDesignerUI.IsOpen) return "interior";
            if (global::BigAmbitions.PlacementSystem.PlacementSystem.IsInPlacementMode) return "placement";
            if (global::CasinoBoatManager.IsOnCasinoBoat) return "casino";
            return "other";
        }

        private byte[] SerializeToBytes(GameInstance instance)
        {
            var context = new OdinSerializer.SerializationContext();
            context.Config.SerializationPolicy = new Player.SaveSystem.SaveGameSerializationPolicy();
            context.Config.DebugContext.ErrorHandlingPolicy = OdinSerializer.ErrorHandlingPolicy.ThrowOnErrors;
            context.ResetInternalReferences();
            var capacity = _lastRawLength > 0 ? _lastRawLength + _lastRawLength / 16 : 0;
            using (var stream = new MemoryStream(capacity))
            {
                OdinSerializer.SerializationUtility.SerializeValue<GameInstance>(instance, stream, OdinSerializer.DataFormat.Binary, context);
                _lastRawLength = (int)stream.Length;
                return stream.ToArray();
            }
        }

        /// <summary>
        /// Its own thread. Walks the live game with a private context, gzips the result
        /// and publishes it. The main thread keeps playing meanwhile, so the snapshot can
        /// mix two moments a few hundred milliseconds apart (accepted: a dashboard
        /// tolerates that), and a collection that changed under the walk makes
        /// OdinSerializer throw: that is caught, the previous bytes stay, and the main
        /// thread is told so it can retry or fall back.
        /// </summary>
        private void SerializeAndCompressOnWorkerThread(GameInstance instance, int day, int hour, string trigger, string facts, string character, string companionDigest)
        {
            byte[] raw;
            var clock = System.Diagnostics.Stopwatch.StartNew();
            try
            {
                raw = SerializeToBytes(instance);
                LinkMod.LogInfo("serialized in " + clock.ElapsedMilliseconds.ToString(CultureInfo.InvariantCulture) + " ms on a worker thread (" + trigger + ")");
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("background serialize failed (" + trigger + "): " + e.GetType().Name + ": " + e.Message);
                MainThreadDispatcher.EnqueueInternal(InternalWork.SaveCompletion, delegate { OnBackgroundFailure(); }, _dispatcherSession);
                return;
            }
            if (_cleared) return;
            CompressAndPublishOnWorkerThread(raw, day, hour, true, false, trigger == "retry", facts, character, companionDigest);
        }

        private void OnBackgroundFailure()
        {
            _busy = false;
            if (_cleared) return;
            _backgroundFailures++;
            _retryPending = true;
            if ((_backgroundFailures >= BackgroundFailuresBeforeFallback || _reprobing) && _backgroundSerialize)
            {
                var why = _reprobing
                    ? "the worker thread failed again on its second chance"
                    : BackgroundFailuresBeforeFallback.ToString(CultureInfo.InvariantCulture) + " background serializes in a row failed";
                _backgroundSerialize = false;
                _reprobing = false;
                _fallbackRuns = 0;
                LinkMod.LogWarn(why + "; serializing on the main thread; the worker gets another chance after " +
                                FallbackRunsBeforeReprobe.ToString(CultureInfo.InvariantCulture) + " fallback refreshes.");
            }
        }

        private void CompressAndPublishOnWorkerThread(byte[] raw, int day, int hour, bool fromWorker, bool fallbackRun, bool wasRetry, string facts, string character, string companionDigest)
        {
            try
            {
                var gz = SaveGameSerializationHelper.CompressBytes(raw);
                if (gz == null) throw new InvalidOperationException("CompressBytes returned null");

                var hash = BuildingFacts.Hash(gz);
                var now = DateTime.UtcNow;
                var unixSeconds = (long)(now - UnixEpoch).TotalSeconds;
                var iso = now.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", CultureInfo.InvariantCulture);

                MainThreadDispatcher.EnqueueInternal(InternalWork.SaveCompletion, delegate
                {
                    if (_cleared) return;
                    try
                    {
                        if (SaveGameManager.Current == null || SaveGameManager.Current.characterId != character
                            || BuildingFacts.Capture(SaveGameManager.Current) != facts
                            || CompanionSnapshots.CurrentDigest(SaveGameManager.Current) != companionDigest)
                        {
                            _busy = false;
                            _retryPending = true;
                            return;
                        }
                    }
                    catch (Exception e)
                    {
                        LinkMod.LogWarn("building facts or companion state changed during refresh: " + e.Message);
                        _busy = false;
                        _retryPending = true;
                        return;
                    }
                    var seconds = Math.Max(unixSeconds, _lastStampSeconds + 1);
                    _lastStampSeconds = seconds;
                    var stamp = day.ToString(CultureInfo.InvariantCulture) + "-" +
                                hour.ToString(CultureInfo.InvariantCulture) + "-" +
                                seconds.ToString(CultureInfo.InvariantCulture);
                    _current = new Snapshot(gz, stamp, day, iso, BuildingFacts.Bind(facts, stamp, hash), character);
                    _busy = false;
                    _backgroundFailures = 0;
                    if (fromWorker) _reprobing = false;
                    if (!fromWorker && fallbackRun && !_backgroundSerialize && ++_fallbackRuns >= FallbackRunsBeforeReprobe)
                    {
                        _backgroundSerialize = true;
                        _reprobing = true;
                        _fallbackRuns = 0;
                        LinkMod.LogInfo("trying the worker thread again after " + FallbackRunsBeforeReprobe.ToString(CultureInfo.InvariantCulture) + " fallback refreshes.");
                    }
                }, _dispatcherSession);
            }
            catch (Exception e)
            {
                LinkMod.LogError("compressing the save failed: " + e);
                MainThreadDispatcher.EnqueueInternal(InternalWork.SaveCompletion, delegate { _busy = false; _retryPending = !wasRetry; }, _dispatcherSession);
            }
        }
    }
}
