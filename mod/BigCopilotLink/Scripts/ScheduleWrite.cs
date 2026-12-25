using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using Entities;

namespace BigCopilotLink
{
    public static class ScheduleWrite
    {
        private const string HeadquartersType = "ba:businesstype_headquarters";
        private const string CinemaType = "ba:businesstype_cinema";
        private const string CinemaScreen = "ba:itemname_screencinema";

        private const int ShiftLengthCap = 12;

        private const int OverworkedHours = 14;

        public sealed class Request
        {
            public WireAddress Address;
            public string Expect;
            public bool OpenAllHours;
            public readonly List<DayReq> Days = new List<DayReq>();
        }

        public sealed class DayReq
        {
            public int D;
            public readonly List<ShiftReq> Shifts = new List<ShiftReq>();
        }

        public sealed class ShiftReq
        {
            public double F;
            public double T;
            public string EmployeeId;
            public string ItemInstanceId;
        }

        internal struct Line
        {
            public int D;
            public int From;
            public int To;
            public string Employee;
            public string Item;
            public int Type;
        }

        public sealed class UndoState
        {
            internal WireAddress Address;
            internal readonly List<ScheduleDay> Days = new List<ScheduleDay>();
            internal readonly List<List<WorkShift>> Shifts = new List<List<WorkShift>>();
            internal bool OpenedHours;
            internal readonly List<bool> Opened = new List<bool>();
            internal readonly List<bool> WasOpen = new List<bool>();
            internal readonly List<List<OpeningHourSlot>> Slots = new List<List<OpeningHourSlot>>();
            internal string PrintAfter;
        }

        internal sealed class ShiftCheck
        {
            public int D;
            public int Index;
            public ShiftReq Req;
            public string Error;
            public WorkShiftType Type;
        }

        public static Request Parse(Dictionary<string, object> root)
        {
            var req = new Request
            {
                Address = WriteService.ParseAddress(root, "address", "body"),
                Expect = JsonReader.Str(root, "expect", "body", true),
                OpenAllHours = JsonReader.Bool(root, "openAllHours", "body", false)
            };
            ParseDays(root, "body", req);
            return req;
        }

        internal static void ParseDays(Dictionary<string, object> obj, string at, Request req)
        {
            var seen = new HashSet<int>();
            var days = JsonReader.OptArr(obj, "days", at);
            for (var i = 0; i < days.Count; i++)
            {
                var path = at + ".days[" + i + "]";
                var dobj = JsonReader.Obj(days[i], path);
                var d = JsonReader.Num(dobj, "d", path);
                if (!JsonReader.IsWhole(d, 0, 6)) throw new BadRequestException(path + ".d must be 0 to 6");
                var day = new DayReq { D = (int)d };
                if (!seen.Add(day.D)) throw new BadRequestException(path + ".d repeats a day");
                var shifts = JsonReader.OptArr(dobj, "shifts", path);
                for (var j = 0; j < shifts.Count; j++)
                {
                    var spath = path + ".shifts[" + j + "]";
                    var sobj = JsonReader.Obj(shifts[j], spath);
                    day.Shifts.Add(new ShiftReq
                    {
                        F = JsonReader.Num(sobj, "f", spath),
                        T = JsonReader.Num(sobj, "t", spath),
                        EmployeeId = JsonReader.Str(sobj, "employeeId", spath, true),
                        ItemInstanceId = JsonReader.Str(sobj, "itemInstanceId", spath, false)
                    });
                }
                req.Days.Add(day);
            }
        }

        public static WriteAnswer Run(WriteService ws, Request req, bool dryRun)
        {
            var reg = WriteService.FindRegistration(req.Address);
            var siteError = (string)null;
            var liveDays = reg != null && reg.scheduleDays != null ? reg.scheduleDays : new List<ScheduleDay>();
            var before = Lines(liveDays);
            var beforePrint = Print(before);

            if (reg == null) siteError = "not_found";
            else if (!string.Equals(req.Expect, beforePrint, StringComparison.OrdinalIgnoreCase)) siteError = "changed";
            else if (!reg.RentedByPlayer) siteError = "not_rented";
            else if (reg.businessTypeName == HeadquartersType) siteError = "headquarters";
            else if (WriteService.ScheduleScreenOpenOn(reg)) siteError = "screen_open";

            var dayByD = DaysByIndex(liveDays);
            if (reg != null)
                foreach (var day in req.Days)
                    if (!dayByD.ContainsKey(day.D))
                        return WriteAnswer.BadRequest("the business has no schedule day " + day.D.ToString(CultureInfo.InvariantCulture));

            var checks = reg != null ? CheckShifts(reg, req, null) : new List<ShiftCheck>();
            var failed = siteError != null || checks.Exists(c => c.Error != null);

            var after = Passed(checks);
            Dictionary<int, bool> openAfter;
            var opens = Opens(dayByD, req.OpenAllHours, out openAfter);

            var noOp = !failed && opens.Count == 0 && Print(Owned(dayByD)) == Print(after);

            if (!failed)
            {
                var refusal = ModOwnership.Check("schedule", dryRun ? "review" : "apply",
                    new[] { OwnershipTarget(reg, req.Address, after, req.OpenAllHours, null) });
                if (refusal.HasValue) return refusal.Value;
            }
            if (dryRun || failed)
                return Answer(req.Address, reg, dryRun, failed, false, null, siteError, checks, before, after, openAfter, !failed && opens.Count > 0);

            if (noOp)
            {
                ws.ScheduleUndo = null;
                return Answer(req.Address, reg, false, false, false, ws.RefreshAfterWrite(), null, checks, before, after, openAfter, false);
            }

            var undo = Record(reg, req.Address, opens);

            ReplaceDays(dayByD, checks, opens);

            undo.PrintAfter = Print(Lines(liveDays));
            ws.ScheduleUndo = undo;
            AfterShiftChange(reg, Employees(before, after));
            var stamp = ws.Applied("bigcopilotlink_notify_schedule", reg.BusinessName);
            return Answer(req.Address, reg, false, false, false, stamp, null, checks, before, after, openAfter, undo.OpenedHours);
        }

        private static Dictionary<int, ScheduleDay> DaysByIndex(List<ScheduleDay> liveDays)
        {
            var dayByD = new Dictionary<int, ScheduleDay>();
            foreach (var sd in liveDays)
                if (sd != null && !dayByD.ContainsKey(DayIndex(sd))) dayByD[DayIndex(sd)] = sd;
            return dayByD;
        }

        private static List<Line> Passed(List<ShiftCheck> checks)
        {
            var after = new List<Line>();
            foreach (var c in checks)
            {
                if (c.Error != null) continue;
                after.Add(new Line
                {
                    D = c.D, From = (int)c.Req.F, To = (int)c.Req.T, Employee = c.Req.EmployeeId,
                    Item = c.Req.ItemInstanceId ?? "", Type = (int)c.Type
                });
            }
            return after;
        }

        private static HashSet<int> Opens(Dictionary<int, ScheduleDay> dayByD, bool openAllHours, out Dictionary<int, bool> openAfter)
        {
            var opens = new HashSet<int>();
            openAfter = new Dictionary<int, bool>();
            foreach (var pair in dayByD)
            {
                if (openAllHours && !IsOpenAllDay(pair.Value)) opens.Add(pair.Key);
                openAfter[pair.Key] = openAllHours || pair.Value.isOpen;
            }
            return opens;
        }

        private static List<Line> Owned(Dictionary<int, ScheduleDay> dayByD)
        {
            var owned = new List<Line>();
            foreach (var pair in dayByD) owned.AddRange(Lines(new List<ScheduleDay> { pair.Value }));
            return owned;
        }

        private static void ReplaceDays(Dictionary<int, ScheduleDay> dayByD, List<ShiftCheck> checks, HashSet<int> opens)
        {
            foreach (var pair in dayByD)
            {
                var sd = pair.Value;
                var d = pair.Key;
                if (sd.workShifts == null) sd.workShifts = new List<WorkShift>();
                sd.workShifts.Clear();
                foreach (var c in checks)
                {
                    if (c.D != d) continue;
                    sd.workShifts.Add(new WorkShift
                    {
                        startingHour = (int)c.Req.F,
                        endingHour = (int)c.Req.T,
                        employeeId = c.Req.EmployeeId,
                        itemInstanceId = string.IsNullOrEmpty(c.Req.ItemInstanceId) ? null : c.Req.ItemInstanceId,
                        type = c.Type
                    });
                }
                if (opens.Contains(d)) OpenAllDay(sd);
            }
        }

        internal static UndoState Record(BuildingRegistration reg, WireAddress address, HashSet<int> opens)
        {
            var undo = new UndoState { Address = address };
            var liveDays = reg.scheduleDays ?? new List<ScheduleDay>();
            var dayByD = DaysByIndex(liveDays);
            foreach (var sd in liveDays)
            {
                if (sd == null) continue;
                DayRecord(undo, sd, dayByD.ContainsValue(sd) && opens.Contains(DayIndex(sd)));
            }
            return undo;
        }

        private static void DayRecord(UndoState undo, ScheduleDay sd, bool opened)
        {
            undo.Days.Add(sd);
            undo.Shifts.Add(CloneShifts(sd.workShifts));
            undo.Opened.Add(opened);
            undo.WasOpen.Add(sd.isOpen);
            undo.Slots.Add(CloneSlots(sd.openingHourSlots));
            if (opened) undo.OpenedHours = true;
        }

        public static WriteAnswer Undo(WriteService ws, UndoState state, bool dryRun)
        {
            var reg = WriteService.FindRegistration(state.Address);
            var siteError = UndoSiteError(reg, state, null);
            var restore = PrepareRestore(reg, state);

            var failed = siteError != null;
            var noChecks = new List<ShiftCheck>();
            if (!failed)
            {
                var refusal = ModOwnership.Check("schedule", "undo", new[] { OwnershipTarget(reg, state.Address, restore.Restored, false, state) });
                if (refusal.HasValue) return refusal.Value;
            }
            if (dryRun || failed)
                return Answer(state.Address, reg, dryRun, failed, true, null, siteError, noChecks, restore.Current, restore.Restored, restore.OpenAfter, state.OpenedHours);

            RestoreDays(state);
            AfterRestore(restore);
            ws.ScheduleUndo = null;
            var stamp = ws.Applied("bigcopilotlink_notify_undo_schedule", reg.BusinessName);
            return Answer(state.Address, reg, false, false, true, stamp, null, noChecks, restore.Current, restore.Restored, restore.OpenAfter, state.OpenedHours);
        }

        internal static string UndoSiteError(BuildingRegistration reg, UndoState state, Assignments calls)
        {
            var liveDays = reg != null && reg.scheduleDays != null ? reg.scheduleDays : new List<ScheduleDay>();

            var hoursHold = true;
            for (var i = 0; i < state.Days.Count; i++)
                if (state.Opened[i] && !IsOpenAllDay(state.Days[i])) hoursHold = false;

            if (reg == null || Print(Lines(liveDays)) != state.PrintAfter || !state.Days.TrueForAll(liveDays.Contains) || !hoursHold)
                return "changed";
            if (!reg.RentedByPlayer) return "not_rented";
            if (WriteService.ScheduleScreenOpenOn(reg)) return "screen_open";
            if (!StillValid(reg, state, calls)) return "changed";
            return null;
        }

        internal sealed class Restore
        {
            internal UndoState State;
            internal BuildingRegistration Reg;
            internal List<Line> Current;
            internal List<Line> Restored;
            internal Dictionary<int, bool> OpenAfter;
        }

        internal static Restore PrepareRestore(BuildingRegistration reg, UndoState state)
        {
            var liveDays = reg != null && reg.scheduleDays != null ? reg.scheduleDays : new List<ScheduleDay>();
            var restore = new Restore
            {
                State = state, Reg = reg, Current = Lines(liveDays),
                Restored = new List<Line>(), OpenAfter = new Dictionary<int, bool>()
            };
            for (var i = 0; i < state.Days.Count; i++)
            {
                var d = DayIndex(state.Days[i]);
                foreach (var ws0 in state.Shifts[i]) restore.Restored.Add(ToLine(d, ws0));
                restore.OpenAfter[d] = state.Opened[i] ? state.WasOpen[i] : state.Days[i].isOpen;
            }
            return restore;
        }

        internal static void RestoreDays(UndoState state)
        {
            for (var i = 0; i < state.Days.Count; i++)
            {
                var sd = state.Days[i];
                if (sd.workShifts == null) sd.workShifts = new List<WorkShift>();
                sd.workShifts.Clear();
                sd.workShifts.AddRange(CloneShifts(state.Shifts[i]));
                if (!state.Opened[i]) continue;
                sd.isOpen = state.WasOpen[i];
                if (sd.openingHourSlots == null) sd.openingHourSlots = new List<OpeningHourSlot>();
                sd.openingHourSlots.Clear();
                sd.openingHourSlots.AddRange(CloneSlots(state.Slots[i]));
            }
        }

        internal static void AfterRestore(Restore restore)
        {
            AfterShiftChange(restore.Reg, Employees(restore.Current, restore.Restored));
        }

        internal static void WriteRestore(JsonWriter w, Restore restore)
        {
            WeekFields(w, restore.Current, restore.Restored, restore.OpenAfter, restore.State.OpenedHours, null);
        }

        internal static Dictionary<string, object> OwnershipTarget(BuildingRegistration reg, WireAddress address,
            List<Line> lines, bool openAllHours, UndoState restore)
        {
            var target = ModOwnership.Target(address);
            var week = new List<object>();
            var live = DaysByIndex(reg.scheduleDays ?? new List<ScheduleDay>());
            for (var d = 0; d < 7; d++)
            {
                ScheduleDay day;
                if (!live.TryGetValue(d, out day)) continue;
                var i = restore == null ? -1 : restore.Days.FindIndex(sd => DayIndex(sd) == d);
                var restored = i >= 0 && restore.Opened[i];
                var isOpen = openAllHours || (restored ? restore.WasOpen[i] : day.isOpen);
                var hours = new List<object>();
                if (isOpen)
                {
                    if (openAllHours) hours.Add(new Dictionary<string, object> { { "from", 0 }, { "to", 24 } });
                    else foreach (var slot in (restored ? restore.Slots[i] : day.openingHourSlots) ?? new List<OpeningHourSlot>())
                        if (slot != null) hours.Add(new Dictionary<string, object> { { "from", slot.startingHour }, { "to", slot.endingHour } });
                }
                var shifts = new List<object>();
                foreach (var line in lines)
                    if (line.D == d) shifts.Add(new Dictionary<string, object> { { "from", line.From }, { "to", line.To },
                        { "employeeId", line.Employee }, { "itemInstanceId", string.IsNullOrEmpty(line.Item) ? null : line.Item } });
                week.Add(new Dictionary<string, object> { { "day", d }, { "isOpen", isOpen }, { "hours", hours }, { "shifts", shifts } });
            }
            target["week"] = week;
            return target;
        }

        internal static Dictionary<string, object> OwnershipCurrent(BuildingRegistration reg, WireAddress address, HashSet<string> removed)
        {
            var lines = Lines(reg.scheduleDays ?? new List<ScheduleDay>());
            if (removed != null) lines.RemoveAll(line => removed.Contains(line.Employee));
            return OwnershipTarget(reg, address, lines, false, null);
        }

        internal sealed class Assignments
        {
            internal readonly Dictionary<string, EmployeeInstance> People = new Dictionary<string, EmployeeInstance>(StringComparer.Ordinal);
            internal readonly Dictionary<string, Address> Where = new Dictionary<string, Address>(StringComparer.Ordinal);
            internal readonly HashSet<string> Dropped = new HashSet<string>(StringComparer.Ordinal);
        }

        internal sealed class Week
        {
            internal BuildingRegistration Reg;
            internal Request Req;
            internal List<Line> Before;
            internal Dictionary<int, ScheduleDay> DayByD;
            internal List<ShiftCheck> Checks;
            internal List<Line> After;
            internal HashSet<int> Opens;
            internal Dictionary<int, bool> OpenAfter;

            internal bool Failed
            {
                get { return Checks.Exists(c => c.Error != null); }
            }
        }

        internal static string LivePrint(BuildingRegistration reg)
        {
            return Print(Lines(reg.scheduleDays ?? new List<ScheduleDay>()));
        }

        internal static int MissingDay(BuildingRegistration reg, Request req)
        {
            var dayByD = DaysByIndex(reg.scheduleDays ?? new List<ScheduleDay>());
            foreach (var day in req.Days)
                if (!dayByD.ContainsKey(day.D)) return day.D;
            return -1;
        }

        internal static Week CheckWeek(BuildingRegistration reg, Request req, Assignments calls)
        {
            var liveDays = reg.scheduleDays ?? new List<ScheduleDay>();
            var week = new Week { Reg = reg, Req = req, Before = Lines(liveDays), DayByD = DaysByIndex(liveDays) };
            week.Checks = CheckShifts(reg, req, calls);
            week.After = Passed(week.Checks);
            week.Opens = Opens(week.DayByD, req.OpenAllHours, out week.OpenAfter);
            return week;
        }

        internal static void WriteWeek(JsonWriter w, Week week, bool ok, HashSet<string> away)
        {
            WeekFields(w, week.Before, week.After, week.OpenAfter, ok && week.Opens.Count > 0, away);
        }

        internal static bool ApplyWeek(Week week)
        {
            var current = Owned(week.DayByD);
            if (week.Opens.Count == 0 && Print(current) == Print(week.After)) return false;
            ReplaceDays(week.DayByD, week.Checks, week.Opens);
            var ids = Employees(week.Before, current);
            foreach (var l in week.After) if (!string.IsNullOrEmpty(l.Employee)) ids.Add(l.Employee);
            AfterShiftChange(week.Reg, ids);
            return true;
        }

        private static List<ShiftCheck> CheckShifts(BuildingRegistration reg, Request req, Assignments calls)
        {
            var site = new Site(reg);
            var checks = new List<ShiftCheck>();

            foreach (var day in req.Days)
            {
                var dayChecks = new List<ShiftCheck>();
                for (var i = 0; i < day.Shifts.Count; i++)
                {
                    var s = day.Shifts[i];
                    if (calls != null && s.EmployeeId != null && calls.Dropped.Contains(s.EmployeeId)) continue;
                    var c = new ShiftCheck { D = day.D, Index = i, Req = s, Type = WorkShiftType.Default };
                    dayChecks.Add(c);

                    if (!JsonReader.IsWhole(s.F, 0, 24) || !JsonReader.IsWhole(s.T, 0, 24) || s.F >= s.T || s.T - s.F > ShiftLengthCap)
                    {
                        c.Error = "bad_hours";
                        continue;
                    }

                    WorkShiftType type;
                    c.Error = CheckPost(site, s.EmployeeId, s.ItemInstanceId, calls, out type);
                    c.Type = type;
                }

                for (var j = 0; j < dayChecks.Count; j++)
                {
                    var b = dayChecks[j];
                    if (b.Error != null) continue;
                    for (var i = 0; i < j; i++)
                    {
                        var a = dayChecks[i];
                        if (a.Error != null || !(a.Req.F < b.Req.T && b.Req.F < a.Req.T)) continue;
                        if (a.Req.EmployeeId == b.Req.EmployeeId)
                        {
                            b.Error = "overlap_person";
                            break;
                        }
                        if (!string.IsNullOrEmpty(b.Req.ItemInstanceId) && a.Req.ItemInstanceId == b.Req.ItemInstanceId)
                        {
                            b.Error = "overlap_station";
                            break;
                        }
                    }
                }
                checks.AddRange(dayChecks);
            }
            return checks;
        }

        private sealed class Site
        {
            public readonly Address Address;
            public readonly Dictionary<string, BigAmbitions.Items.ItemInstance> Stations;

            public Site(BuildingRegistration reg)
            {
                Address = WriteService.GameAddress(reg);
                Stations = Workstations(reg);
            }
        }

        private static string CheckPost(Site site, string employeeId, string itemInstanceId, Assignments calls, out WorkShiftType type)
        {
            type = WorkShiftType.Default;
            EmployeeInstance employee = null;
            Address assigned = null;
            if (calls != null && employeeId != null && calls.People.TryGetValue(employeeId, out employee))
            {
                assigned = calls.Where[employeeId];
            }
            else
            {
                employee = string.IsNullOrEmpty(employeeId) ? null : Helpers.EmployeeHelper.GetEmployeeById(employeeId, false);
                if (employee != null && calls != null && employee.IsCandidate) employee = null;
                if (employee != null) assigned = employee.assignedAddress;
            }
            if (employee == null || !WriteService.SameAddress(assigned, site.Address)) return "not_assigned";

            if (string.IsNullOrEmpty(itemInstanceId)) return "no_station";

            BigAmbitions.Items.ItemInstance station;
            if (!site.Stations.TryGetValue(itemInstanceId, out station)) return "no_station";
            if (!HasSkillFor(employee, station)) return "no_skill";
            if (global::UI.Smartphone.Apps.BizMan.Schedule.ScheduleHelper.IsCleaningStation(station)) type = WorkShiftType.Cleaning;
            return null;
        }

        private static bool StillValid(BuildingRegistration reg, UndoState state, Assignments calls)
        {
            var site = new Site(reg);
            foreach (var shifts in state.Shifts)
            foreach (var ws in shifts)
            {
                WorkShiftType type;
                if (CheckPost(site, ws.employeeId, ws.itemInstanceId, calls, out type) != null) return false;
            }
            return true;
        }

        private static Dictionary<string, BigAmbitions.Items.ItemInstance> Workstations(BuildingRegistration reg)
        {
            var result = new Dictionary<string, BigAmbitions.Items.ItemInstance>(StringComparer.Ordinal);
            var assignable = new List<BigAmbitions.Items.ItemInstance>();
            reg.GetAssignableItems(assignable);
            foreach (var item in assignable)
                if (item != null && item.id != null) result[item.id] = item;
            if (reg.businessTypeName == CinemaType && reg.itemInstances != null)
                foreach (var item in reg.itemInstances.Values)
                    if (item != null && item.id != null && item.itemName == CinemaScreen) result[item.id] = item;
            return result;
        }

        private static bool HasSkillFor(EmployeeInstance employee, BigAmbitions.Items.ItemInstance station)
        {
            var item = station.ItemCached;
            if (item == null || item.suitableSkills == null || employee.characterData == null || employee.characterData.skills == null)
                return false;
            foreach (var skill in employee.characterData.skills)
                if (skill != null && Array.IndexOf(item.suitableSkills, skill.name) >= 0) return true;
            return false;
        }

        private static void OpenAllDay(ScheduleDay sd)
        {
            sd.isOpen = true;
            if (sd.openingHourSlots == null) sd.openingHourSlots = new List<OpeningHourSlot>();
            sd.openingHourSlots.Clear();
            sd.openingHourSlots.Add(new OpeningHourSlot(0, 24));
        }

        private static bool IsOpenAllDay(ScheduleDay sd)
        {
            if (!sd.isOpen || sd.openingHourSlots == null || sd.openingHourSlots.Count != 1) return false;
            var slot = sd.openingHourSlots[0];
            return slot != null && slot.startingHour == 0 && slot.endingHour == 24;
        }

        private static void AfterShiftChange(BuildingRegistration reg, HashSet<string> employeeIds)
        {
            var address = WriteService.GameAddress(reg);
            var security = Guard("allowtheft", () =>
            {
                var type = Helpers.BusinessTypeHelper.GetData(reg);
                return type != null && type.HasTag(BigAmbitions.Tags.TagRef.Businesstag.allowtheft);
            });

            foreach (var id in employeeIds)
            {
                var employee = Helpers.EmployeeHelper.GetEmployeeById(id, false);
                if (employee == null || employee.IsCandidate) continue;
                Guard("the employee update", () =>
                {
                    employee.UpdateWeeklyHoursAndDays(null);
                    employee.UpdateAssignedWorkStationItems();
                    if (employee.HasAnySkillWithTag(BigAmbitions.Tags.TagRef.Skilltag.affectssecurity)) security = true;
                    if (!employee.IsAssignedToAnyWorkShift())
                    {
                        employee.UnAssignWork();
                        employee.AddTodoTask(TodoTaskType.EmployeeIdle, true);
                    }
                    return true;
                });
            }

            if (security) Guard("the security level", () => { Helpers.BusinessSecurityHelper.UpdateSecurityLevel(reg); return true; });
            Guard("the to-do recheck", () =>
            {
                var uis = global::UI.UIs.Instance;
                if (uis != null && uis.tasksUI != null) uis.tasksUI.forceCheckForCompletedTodoTasks = true;
                return true;
            });

            Guard("the customer entries", () =>
            {
                global::AI.Customers.CustomerEntries.CustomerEntriesHelper.UpdateCustomerEntriesForPlayerBusiness(reg, TimeHelper.GetDayOfWeek());
                return true;
            });
            Guard("the theater check", () => { Helpers.BusinessHelper.CheckIfTheaterHasNoActors(reg); return true; });
            Guard("the missing-employee alert", () =>
            {
                if (!Helpers.BusinessHelper.IsMissingEmployeeTaskActive(reg)) Helpers.BusinessHelper.ForceRecheckMissingEmployeeAlert(reg);
                return true;
            });
            Guard("the building change event", () =>
            {
                var handler = GlobalEvents.onBuildingRegistrationChange;
                if (handler != null) handler(address);
                return true;
            });
        }

        private static bool Guard(string what, Func<bool> call)
        {
            try
            {
                return call();
            }
            catch (Exception e)
            {
                LinkMod.LogWarn(what + " after a schedule write failed: " + e.Message);
                return false;
            }
        }

        private static int DayIndex(ScheduleDay sd)
        {
            return (int)sd.day % 7;
        }

        private static Line ToLine(int d, WorkShift ws)
        {
            return new Line
            {
                D = d, From = ws.startingHour, To = ws.endingHour,
                Employee = ws.employeeId ?? "", Item = ws.itemInstanceId ?? "", Type = (int)ws.type
            };
        }

        private static List<Line> Lines(List<ScheduleDay> days)
        {
            var lines = new List<Line>();
            foreach (var sd in days)
            {
                if (sd == null || sd.workShifts == null) continue;
                var d = DayIndex(sd);
                foreach (var ws in sd.workShifts)
                    if (ws != null) lines.Add(ToLine(d, ws));
            }
            return lines;
        }

        private static string Print(List<Line> lines)
        {
            var texts = new List<string>(lines.Count);
            foreach (var l in lines)
                texts.Add(l.D.ToString(CultureInfo.InvariantCulture) + "|" +
                          l.From.ToString(CultureInfo.InvariantCulture) + "|" +
                          l.To.ToString(CultureInfo.InvariantCulture) + "|" +
                          (l.Employee ?? "") + "|" + (l.Item ?? "") + "|" +
                          l.Type.ToString(CultureInfo.InvariantCulture));
            texts.Sort(string.CompareOrdinal);
            var hash = 0x811c9dc5u;
            foreach (var b in Encoding.UTF8.GetBytes(string.Join("\n", texts)))
            {
                hash ^= b;
                hash = unchecked(hash * 0x01000193u);
            }
            return hash.ToString("x8", CultureInfo.InvariantCulture);
        }

        private static HashSet<string> Employees(List<Line> a, List<Line> b)
        {
            var ids = new HashSet<string>(StringComparer.Ordinal);
            foreach (var l in a) if (!string.IsNullOrEmpty(l.Employee)) ids.Add(l.Employee);
            foreach (var l in b) if (!string.IsNullOrEmpty(l.Employee)) ids.Add(l.Employee);
            return ids;
        }

        private static List<WorkShift> CloneShifts(List<WorkShift> shifts)
        {
            var copy = new List<WorkShift>();
            if (shifts != null)
                foreach (var ws in shifts)
                    if (ws != null) copy.Add(ws.Clone());
            return copy;
        }

        private static List<OpeningHourSlot> CloneSlots(List<OpeningHourSlot> slots)
        {
            var copy = new List<OpeningHourSlot>();
            if (slots != null)
                foreach (var s in slots)
                    if (s != null) copy.Add(s.Clone());
            return copy;
        }

        private static WriteAnswer Answer(WireAddress address, BuildingRegistration reg, bool dryRun, bool failed, bool undo,
            string stamp, string siteError, List<ShiftCheck> checks, List<Line> before, List<Line> after,
            Dictionary<int, bool> openAfter, bool openedHours)
        {
            var w = new JsonWriter();
            w.BeginObject();
            var status = 200;
            if (failed && !dryRun)
            {
                status = 409;
                w.Prop("error", siteError == "changed" ? "changed" : "refused");
            }
            w.Prop("siteError", siteError);
            w.Prop("ok", !failed);
            w.Prop("kind", "schedule");
            w.Prop("dryRun", dryRun);
            if (undo) w.Prop("undo", true);
            if (stamp != null) w.Prop("stamp", stamp);
            WriteService.WriteAddress(w, "address", address.Street, address.Number);
            w.Prop("business", reg != null ? reg.BusinessName : null);
            WeekFields(w, before, after, openAfter, openedHours, null);

            w.BeginArray("rows");
            var refused = status == 409;
            if (refused && siteError != null && siteError != "changed")
            {
                w.BeginObject();
                w.Prop("error", siteError);
                w.EndObject();
            }
            foreach (var c in checks)
            {
                if (c.Error == null || (refused && siteError == "changed")) continue;
                w.BeginObject();
                w.Prop("d", c.D);
                w.Prop("i", c.Index);
                w.Prop("error", c.Error);
                w.EndObject();
            }
            w.EndArray();
            w.EndObject();
            return new WriteAnswer(status, w.ToString());
        }

        private static void WeekFields(JsonWriter w, List<Line> before, List<Line> after, Dictionary<int, bool> openAfter,
            bool openedHours, HashSet<string> away)
        {
            w.BeginObject("before");
            w.Prop("shifts", before.Count);
            w.Prop("print", Print(before));
            w.EndObject();
            w.BeginObject("after");
            w.Prop("shifts", after.Count);
            w.Prop("print", Print(after));
            w.EndObject();
            w.Prop("removed", before.Count);
            w.Prop("added", after.Count);
            w.Prop("openedHours", openedHours);

            var afterIds = Employees(after, new List<Line>());
            var left = new List<string>();
            foreach (var l in before)
                if (!string.IsNullOrEmpty(l.Employee) && !afterIds.Contains(l.Employee) && !left.Contains(l.Employee)
                    && (away == null || !away.Contains(l.Employee)))
                    left.Add(l.Employee);
            w.BeginArray("leftWithout");
            foreach (var id in left)
            {
                w.BeginObject();
                w.Prop("employeeId", id);
                w.Prop("name", NameOf(id));
                w.EndObject();
            }
            w.EndArray();

            var hours = new Dictionary<string, int>(StringComparer.Ordinal);
            var order = new List<string>();
            foreach (var l in after)
            {
                bool open;
                if (string.IsNullOrEmpty(l.Employee) || !openAfter.TryGetValue(l.D, out open) || !open) continue;
                var key = l.Employee + "|" + l.D.ToString(CultureInfo.InvariantCulture);
                int sum;
                if (!hours.TryGetValue(key, out sum)) order.Add(key);
                hours[key] = sum + (l.To - l.From);
            }
            w.BeginArray("warnings");
            foreach (var key in order)
            {
                if (hours[key] <= OverworkedHours) continue;
                var bar = key.LastIndexOf('|');
                var id = key.Substring(0, bar);
                w.BeginObject();
                w.Prop("type", "overworked");
                w.Prop("employeeId", id);
                w.Prop("name", NameOf(id));
                w.Prop("d", int.Parse(key.Substring(bar + 1), CultureInfo.InvariantCulture));
                w.Prop("hours", hours[key]);
                w.EndObject();
            }
            w.EndArray();
        }

        private static string NameOf(string employeeId)
        {
            var e = Helpers.EmployeeHelper.GetEmployeeById(employeeId, false);
            return e != null && e.characterData != null ? e.characterData.name : null;
        }
    }
}
