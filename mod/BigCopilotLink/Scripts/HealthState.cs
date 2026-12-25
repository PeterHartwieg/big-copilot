using System;
using System.Threading;

namespace BigCopilotLink
{
    public sealed class HealthState
    {
        public const int AttachedWindowSeconds = 120;

        private volatile int _day;
        private volatile int _hour;
        private volatile float _minute;
        private volatile float _cash;
        private volatile string _character = "";
        private volatile string _company = "";
        private volatile int _build;
        private volatile int _runningBuild;

        private long _lastHealthPollUtcTicks;

        public int Day { get { return _day; } }
        public int Hour { get { return _hour; } }
        public float Minute { get { return _minute; } }
        public float Cash { get { return _cash; } }
        public string Character { get { return _character; } }
        public string Company { get { return _company; } }
        public int Build { get { return _build; } }
        public int RunningBuild { get { return _runningBuild; } }

        public DateTime LastHealthPollUtc
        {
            get { return new DateTime(Interlocked.Read(ref _lastHealthPollUtcTicks), DateTimeKind.Utc); }
        }

        public void MarkHealthPolled()
        {
            Interlocked.Exchange(ref _lastHealthPollUtcTicks, DateTime.UtcNow.Ticks);
        }

        public bool Attached
        {
            get
            {
                var ticks = Interlocked.Read(ref _lastHealthPollUtcTicks);
                if (ticks == 0L) return false;
                var age = DateTime.UtcNow - new DateTime(ticks, DateTimeKind.Utc);
                return age.TotalSeconds <= AttachedWindowSeconds;
            }
        }

        public void RefreshOnMainThread()
        {
            _day = TimeHelper.CurrentDay;
            _hour = TimeHelper.CurrentHour;
            _minute = TimeHelper.CurrentMinute;

            var stamped = 0;
            var instance = SaveGameManager.Current;
            if (instance != null)
            {
                _cash = instance.Money;
                _character = instance.characterId ?? "";
                _company = instance.SaveGameName ?? "";
                stamped = instance.buildNumberAtLastSave;
            }

            var next = RememberBuild(ReadRunningBuild(), stamped, _build, _runningBuild);
            _build = next[0];
            _runningBuild = next[1];
        }

        internal static int[] RememberBuild(int live, int stamped, int held, int running)
        {
            if (live > 0)
            {
                running = live;
                held = live;
            }
            else if (held == 0 && stamped > 0)
            {
                held = stamped;
            }
            return new[] { held, running };
        }

        private static int ReadRunningBuild()
        {
            try
            {
                var version = GameVersion.GetCurrent();
                if (version != null && version.buildNumber > 0) return version.buildNumber;
            }
            catch (Exception)
            {
                // A version we cannot read is not worth failing health over.
            }
            return 0;
        }

    }
}
