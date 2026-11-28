using System;
using System.Collections.Generic;
using System.Globalization;
using System.Reflection;
using Entities;

namespace BigCopilotLink
{
    public static class HireWrite
    {
        private const string HeadquartersType = "ba:businesstype_headquarters";
        private const string EmptyType = "ba:businesstype_empty";
        private const string CleaningSkill = "ba:skill_cleaning";
        private const string SecuritySkill = "ba:skill_securityguard";
        private const string DriverSkill = "ba:skill_deliverydriver";

        public sealed class Request
        {
            public readonly List<SiteReq> Sites = new List<SiteReq>();
            public readonly List<HireReq> Hires = new List<HireReq>();
            public readonly List<MoveReq> Moves = new List<MoveReq>();
        }

        public sealed class SiteReq
        {
            public WireAddress Address;
            public ScheduleWrite.Request Week;
        }

        public sealed class HireReq
        {
            public string CandidateId;
            public WireAddress Address;
            public double Wage;
        }

        public sealed class MoveReq
        {
            public string EmployeeId;
            public bool HasFrom;
            public WireAddress From;
            public WireAddress To;
        }

        private sealed class SiteState
        {
            public SiteReq Req;
            public BuildingRegistration Reg;
            public string Error;
            public HashSet<string> Accepts;
            public ScheduleWrite.Week Week;
        }

        private sealed class Moved
        {
            public MoveReq Req;
            public EmployeeInstance Employee;
            public SiteState Target;
            public BuildingRegistration Source;
            public string Name;
            public int ShiftsCleared;
        }

        private sealed class Hired
        {
            public HireReq Req;
            public EmployeeInstance Candidate;
            public SiteState Target;
            public string Name;
            public float Wage;
            public int? HoursLeft;
        }

        private sealed class Skipped
        {
            public string CandidateId;
            public string Name;
            public int HoursDropped;
        }

        private sealed class Row
        {
            public string Scope;
            public string Id;
            public bool HasAddress;
            public WireAddress Address;
            public bool HasShift;
            public int D;
            public int I;
            public string Error;
        }

        public static Request Parse(Dictionary<string, object> root)
        {
            var req = new Request();
            var sites = JsonReader.Arr(JsonReader.Get(root, "sites"), "body.sites");
            var hires = JsonReader.Arr(JsonReader.Get(root, "hires"), "body.hires");
            var moves = JsonReader.Arr(JsonReader.Get(root, "moves"), "body.moves");

            var siteKeys = new HashSet<string>(StringComparer.Ordinal);
            var assignOnly = new HashSet<string>(StringComparer.Ordinal);
            for (var i = 0; i < sites.Count; i++)
            {
                var path = "body.sites[" + i + "]";
                var obj = JsonReader.Obj(sites[i], path);
                var site = new SiteReq { Address = WriteService.ParseAddress(obj, "address", path) };
                if (!siteKeys.Add(Key(site.Address))) throw new BadRequestException(path + " names a site twice");
                var openAllHours = JsonReader.Bool(obj, "openAllHours", path, false);
                if (JsonReader.Get(obj, "days") == null)
                {
                    if (JsonReader.Get(obj, "expect") != null)
                        throw new BadRequestException(path + ".expect must be null when days is null");
                    assignOnly.Add(Key(site.Address));
                }
                else
                {
                    site.Week = new ScheduleWrite.Request
                    {
                        Address = site.Address,
                        Expect = JsonReader.Str(obj, "expect", path, true),
                        OpenAllHours = openAllHours
                    };
                    ScheduleWrite.ParseDays(obj, path, site.Week);
                }
                req.Sites.Add(site);
            }

            var people = new HashSet<string>(StringComparer.Ordinal);
            var targets = new HashSet<string>(StringComparer.Ordinal);
            var sources = new HashSet<string>(StringComparer.Ordinal);
            for (var i = 0; i < hires.Count; i++)
            {
                var path = "body.hires[" + i + "]";
                var obj = JsonReader.Obj(hires[i], path);
                var hire = new HireReq
                {
                    CandidateId = JsonReader.Str(obj, "candidateId", path, true),
                    Address = WriteService.ParseAddress(obj, "address", path)
                };
                var expect = JsonReader.Obj(JsonReader.Get(obj, "expect"), path + ".expect");
                hire.Wage = JsonReader.Num(expect, "wage", path + ".expect");
                var seen = JsonReader.Get(obj, "seenHoursLeft");
                if (seen != null && !(seen is double)) throw new BadRequestException(path + ".seenHoursLeft must be a number or null");
                if (!people.Add(hire.CandidateId)) throw new BadRequestException(path + " names someone twice");
                targets.Add(Key(hire.Address));
                req.Hires.Add(hire);
            }
            for (var i = 0; i < moves.Count; i++)
            {
                var path = "body.moves[" + i + "]";
                var obj = JsonReader.Obj(moves[i], path);
                var move = new MoveReq
                {
                    EmployeeId = JsonReader.Str(obj, "employeeId", path, true),
                    HasFrom = JsonReader.Get(obj, "from") != null,
                    To = WriteService.ParseAddress(obj, "to", path)
                };
                if (move.HasFrom)
                {
                    move.From = WriteService.ParseAddress(obj, "from", path);
                    if (Key(move.From) == Key(move.To)) throw new BadRequestException(path + " moves someone to where they are");
                    sources.Add(Key(move.From));
                }
                if (!people.Add(move.EmployeeId)) throw new BadRequestException(path + " names someone twice");
                targets.Add(Key(move.To));
                req.Moves.Add(move);
            }

            foreach (var target in targets)
                if (!siteKeys.Contains(target)) throw new BadRequestException("every hire's and move's target needs its body.sites entry");
            foreach (var site in assignOnly)
                if (!targets.Contains(site) && !sources.Contains(site))
                    throw new BadRequestException("body.sites names a site no hire or move touches, with days null");
            return req;
        }

        private static string Key(WireAddress address)
        {
            return address.Street + "\n" + address.Number.ToString(CultureInfo.InvariantCulture);
        }

        public static WriteAnswer Run(WriteService ws, Request req, bool dryRun)
        {
            var blocked = WriteService.MyEmployeesOpen();
            if (blocked && !dryRun) return WriteService.CannotWrite("myemployees");

            var rows = new List<Row>();

            var sites = new List<SiteState>();
            var byKey = new Dictionary<string, SiteState>(StringComparer.Ordinal);
            foreach (var site in req.Sites)
            {
                var state = CheckSite(site);
                if (state.Reg != null && site.Week != null)
                {
                    var missing = ScheduleWrite.MissingDay(state.Reg, site.Week);
                    if (missing >= 0)
                        return WriteAnswer.BadRequest("the business at " + site.Address.Street + " " +
                            site.Address.Number.ToString(CultureInfo.InvariantCulture) + " has no schedule day " +
                            missing.ToString(CultureInfo.InvariantCulture));
                }
                sites.Add(state);
                byKey[Key(site.Address)] = state;
            }

            var moved = new List<Moved>();
            foreach (var move in req.Moves)
            {
                var target = byKey[Key(move.To)];
                var employee = Helpers.EmployeeHelper.GetEmployeeById(move.EmployeeId, false);
                if (employee != null && employee.IsCandidate) employee = null;

                string error = null;
                if (employee == null) error = "not_found";
                else if (!WriteService.SameAddress(employee.assignedAddress, move.HasFrom ? new Address(move.From.Street, move.From.Number) : null)) error = "changed";
                else if (employee.IsTraining) error = "in_training";
                else if (employee.assignedAddress == null && StreetFoodSnapshot.Reserved(SaveGameManager.Current, move.EmployeeId))
                    error = "changed";
                else if (!Takes(target, employee)) error = "no_skill";
                if (error != null)
                {
                    rows.Add(new Row { Scope = "move", Id = move.EmployeeId, Error = error });
                    continue;
                }

                var source = move.HasFrom ? WriteService.FindRegistration(move.From) : null;
                moved.Add(new Moved
                {
                    Req = move, Employee = employee, Target = target, Source = source,
                    Name = NameOf(employee), ShiftsCleared = employee.HasSkill(DriverSkill) ? 0 : ShiftsOf(source, move.EmployeeId)
                });
            }

            var candidates = Candidates();
            var hired = new List<Hired>();
            var skipped = new List<Skipped>();
            var gone = new HashSet<string>(StringComparer.Ordinal);
            foreach (var hire in req.Hires)
            {
                EmployeeInstance candidate;
                if (!candidates.TryGetValue(hire.CandidateId, out candidate))
                {
                    gone.Add(hire.CandidateId);
                    var known = Helpers.EmployeeHelper.GetEmployeeById(hire.CandidateId, false);
                    skipped.Add(new Skipped { CandidateId = hire.CandidateId, Name = known != null ? NameOf(known) : null });
                    continue;
                }

                var target = byKey[Key(hire.Address)];
                string error = null;
                if (Math.Abs(candidate.hourlyWage - hire.Wage) > 0.005) error = "changed";
                else if (!Takes(target, candidate)) error = "no_skill";
                if (error != null)
                {
                    rows.Add(new Row { Scope = "hire", Id = hire.CandidateId, Error = error });
                    continue;
                }

                hired.Add(new Hired
                {
                    Req = hire, Candidate = candidate, Target = target, Name = NameOf(candidate),
                    Wage = candidate.hourlyWage,
                    HoursLeft = candidate.candidateInfo != null ? candidate.candidateInfo.hoursUntilExpiring : (int?)null
                });
            }

            var calls = new ScheduleWrite.Assignments();
            foreach (var m in moved)
            {
                calls.People[m.Req.EmployeeId] = m.Employee;
                calls.Where[m.Req.EmployeeId] = new Address(m.Req.To.Street, m.Req.To.Number);
            }
            foreach (var h in hired)
            {
                calls.People[h.Req.CandidateId] = h.Candidate;
                calls.Where[h.Req.CandidateId] = new Address(h.Req.Address.Street, h.Req.Address.Number);
            }
            calls.Dropped.UnionWith(gone);
            var away = new HashSet<string>(calls.Where.Keys, StringComparer.Ordinal);

            foreach (var site in sites)
            {
                if (site.Error != null)
                {
                    rows.Add(new Row { Scope = "site", HasAddress = true, Address = site.Req.Address, Error = site.Error });
                    continue;
                }
                if (site.Req.Week == null) continue;

                foreach (var day in site.Req.Week.Days)
                foreach (var shift in day.Shifts)
                {
                    if (shift.EmployeeId == null || !gone.Contains(shift.EmployeeId)) continue;
                    var hours = JsonReader.IsWhole(shift.F, 0, 24) && JsonReader.IsWhole(shift.T, 0, 24) && shift.T > shift.F
                        ? (int)(shift.T - shift.F) : 0;
                    var skip = skipped.Find(s => s.CandidateId == shift.EmployeeId);
                    if (skip != null) skip.HoursDropped += hours;
                }

                site.Week = ScheduleWrite.CheckWeek(site.Reg, site.Req.Week, calls);
                foreach (var c in site.Week.Checks)
                {
                    if (c.Error == null) continue;
                    rows.Add(new Row
                    {
                        Scope = "shift", HasAddress = true, Address = site.Req.Address, HasShift = true,
                        D = c.D, I = c.Index, Error = c.Error
                    });
                }
            }

            var ok = rows.Count == 0 && !blocked;
            if (ok)
            {
                var refusal = ModOwnership.Check("hire", dryRun ? "review" : "apply", OwnershipTargets(hired, moved, sites));
                if (refusal.HasValue) return refusal.Value;
            }
            if (dryRun) return Answer(true, ok, blocked, null, hired, moved, skipped, sites, away, rows);
            if (rows.Count > 0) return Refused(rows);

            return Apply(ws, hired, moved, skipped, sites, away, rows);
        }

        private static SiteState CheckSite(SiteReq site)
        {
            var state = new SiteState { Req = site, Reg = WriteService.FindRegistration(site.Address) };
            var reg = state.Reg;
            if (reg == null)
            {
                state.Error = "not_found";
                return state;
            }

            var offered = reg.RentedByPlayer && !string.IsNullOrEmpty(reg.BusinessName)
                && !string.IsNullOrEmpty(reg.businessTypeName) && reg.businessTypeName != EmptyType;
            if (offered) state.Accepts = Accepts(reg);

            if (site.Week != null && !string.Equals(site.Week.Expect, ScheduleWrite.LivePrint(reg), StringComparison.OrdinalIgnoreCase))
                state.Error = "changed";
            else if (!reg.RentedByPlayer) state.Error = "not_rented";
            else if (!offered) state.Error = "no_business";
            else if (site.Week != null && reg.businessTypeName == HeadquartersType) state.Error = "headquarters";
            else if (WriteService.ScheduleScreenOpenOn(reg)) state.Error = "screen_open";
            return state;
        }

        private static HashSet<string> Accepts(BuildingRegistration reg)
        {
            var skills = new HashSet<string>(StringComparer.Ordinal);
            var business = Helpers.BusinessTypeHelper.GetData(reg);
            var building = Buildings.BuildingTypeHelper.GetData(reg);
            if (business != null && business.employeePrimarySkills != null)
                foreach (var s in business.employeePrimarySkills)
                    if (!string.IsNullOrEmpty(s)) skills.Add(s);
            if (building != null && building.NeedsCleaning) skills.Add(CleaningSkill);
            if (business != null && business.HasTag(BigAmbitions.Tags.TagRef.Businesstag.allowtheft)) skills.Add(SecuritySkill);
            if (building != null && building.requiredBuildingSkills != null && Array.IndexOf(building.requiredBuildingSkills, DriverSkill) >= 0)
                skills.Add(DriverSkill);
            return skills;
        }

        private static bool Takes(SiteState site, EmployeeInstance person)
        {
            if (site.Accepts == null) return true;
            if (person.characterData == null || person.characterData.skills == null) return false;
            foreach (var skill in person.characterData.skills)
                if (skill != null && skill.name != null && site.Accepts.Contains(skill.name)) return true;
            return false;
        }

        private static Dictionary<string, EmployeeInstance> Candidates()
        {
            var byId = new Dictionary<string, EmployeeInstance>(StringComparer.Ordinal);
            var instance = SaveGameManager.Current;
            var list = instance != null ? instance.CandidateEmployeeInstances : null;
            if (list == null) return byId;
            foreach (var c in list)
                if (c != null && c.id != null && !byId.ContainsKey(c.id)) byId[c.id] = c;
            return byId;
        }

        private static int ShiftsOf(BuildingRegistration reg, string employeeId)
        {
            var n = 0;
            if (reg == null || reg.scheduleDays == null) return 0;
            foreach (var sd in reg.scheduleDays)
            {
                if (sd == null || sd.workShifts == null) continue;
                foreach (var shift in sd.workShifts)
                    if (shift != null && shift.employeeId == employeeId) n++;
            }
            return n;
        }

        private static string NameOf(EmployeeInstance person)
        {
            return person != null && person.characterData != null ? person.characterData.name : null;
        }

        private static IEnumerable<Dictionary<string, object>> OwnershipTargets(List<Hired> hired, List<Moved> moved, List<SiteState> sites)
        {
            var targets = new Dictionary<string, Dictionary<string, object>>(StringComparer.Ordinal);
            foreach (var h in hired)
            {
                AddOwnership(targets, ModOwnership.Target(h.Req.Address), true, false, false);
                var prior = h.Candidate.assignedAddress;
                if (prior != null && !string.IsNullOrEmpty(prior.streetName))
                    AddOwnership(targets, ModOwnership.Target(new WireAddress(prior.streetName, prior.streetNumber)), true, false, false);
            }
            foreach (var m in moved)
            {
                AddOwnership(targets, ModOwnership.Target(m.Req.To), false, true, false);
                if (m.Req.HasFrom) AddOwnership(targets, ModOwnership.Target(m.Req.From), false, true, false);
            }
            foreach (var m in moved)
            {
                if (m.Source == null || m.ShiftsCleared == 0) continue;
                var removed = new HashSet<string>(StringComparer.Ordinal);
                foreach (var other in moved)
                    if (ReferenceEquals(other.Source, m.Source) && other.ShiftsCleared > 0) removed.Add(other.Req.EmployeeId);
                AddOwnership(targets, ScheduleWrite.OwnershipCurrent(m.Source, m.Req.From, removed), false, true, true);
            }
            foreach (var site in sites)
                if (site.Week != null) AddOwnership(targets,
                    ScheduleWrite.OwnershipTarget(site.Reg, site.Req.Address, site.Week.After, site.Req.Week.OpenAllHours, null), false, false, true);
            return targets.Values;
        }

        private static void AddOwnership(Dictionary<string, Dictionary<string, object>> targets, Dictionary<string, object> target,
            bool hiring, bool moving, bool scheduling)
        {
            var key = (string)target["street"] + "#" + target["number"];
            Dictionary<string, object> old;
            if (targets.TryGetValue(key, out old))
            {
                hiring |= (bool)old["hiring"]; moving |= (bool)old["moving"]; scheduling |= (bool)old["scheduling"];
                if (!target.ContainsKey("week") && old.ContainsKey("week")) target["week"] = old["week"];
            }
            target["hiring"] = hiring; target["moving"] = moving; target["scheduling"] = scheduling;
            targets[key] = target;
        }

        private static WriteAnswer Apply(WriteService ws, List<Hired> hired, List<Moved> moved, List<Skipped> skipped,
            List<SiteState> sites, HashSet<string> away, List<Row> rows)
        {
            var written = new HashSet<string>(StringComparer.Ordinal);
            string weekBusiness = null;
            var weeks = 0;
            UndoState undo = null;
            try
            {
                undo = RecordUndo(hired, moved, sites);
            }
            catch (Exception e)
            {
                LinkMod.LogError("could not record a hire write's undo: " + e);
            }
            try
            {
                foreach (var m in moved)
                {
                    Move(m);
                    if (m.Source != null && m.ShiftsCleared > 0) written.Add(Key(m.Req.From));
                }
                foreach (var h in hired) Hire(h);
                foreach (var site in sites)
                {
                    if (site.Week == null) continue;
                    written.Add(Key(site.Req.Address));
                    if (!ScheduleWrite.ApplyWeek(site.Week)) continue;
                    weeks++;
                    if (weekBusiness == null) weekBusiness = site.Reg.BusinessName;
                }
            }
            catch (Exception e)
            {
                LinkMod.LogError("a hire write failed part way: " + e);
                ForgetScheduleUndo(ws, written);
                ws.HireUndo = null;
                Finish(ws, hired.Count, moved.Count, weeks, weekBusiness);
                return WriteService.CannotWrite("other");
            }

            ForgetScheduleUndo(ws, written);
            ws.HireUndo = null;
            if (undo != null && hired.Count + moved.Count + weeks > 0)
            {
                try
                {
                    ws.HireUndo = KeepUndo(undo);
                }
                catch (Exception e)
                {
                    LinkMod.LogError("could not keep a hire write's undo: " + e);
                }
            }
            var stamp = Finish(ws, hired.Count, moved.Count, weeks, weekBusiness);
            return Answer(false, true, false, stamp, hired, moved, skipped, sites, away, rows,
                ws.HireUndo != null && !ws.HireUndo.GrantedBonus);
        }

        private static void Move(Moved m)
        {
            var employee = m.Employee;
            var oldAddress = employee.assignedAddress;
            var newAddress = m.Target.Reg.Address;
            Guard("unassigning from all shifts", () => Helpers.EmployeeHelper.UnassignEmployeeFromAllWorkshifts(employee));
            Guard("the fulfilled demand at the new business", () => CustomerDemandHelper.ReloadCachedFulfilled(newAddress));
            if (oldAddress != null)
                Guard("the fulfilled demand at the old business", () => CustomerDemandHelper.ReloadCachedFulfilled(oldAddress));
            Guard("the to-do", () => employee.AddTodoTask(
                employee.IsAssignedToAnyBusiness() ? TodoTaskType.EmployeeIdle : TodoTaskType.EmployeeUnassigned, true));
            employee.assignedAddress = newAddress;
        }

        private static void Hire(Hired h)
        {
            h.Candidate.assignedAddress = h.Target.Reg.Address;
            Helpers.EmployeeHelper.HireCandidate(h.Candidate);
        }

        private static void ForgetScheduleUndo(WriteService ws, HashSet<string> written)
        {
            var undo = ws.ScheduleUndo;
            if (undo != null && written.Contains(Key(undo.Address))) ws.ScheduleUndo = null;
        }

        private static string Finish(WriteService ws, int hires, int moves, int weeks, string weekBusiness)
        {
            string key;
            var data = new Dictionary<string, string>();
            if (hires > 0 && moves > 0) key = "bigcopilotlink_notify_hire_move";
            else if (hires > 0) key = "bigcopilotlink_notify_hire";
            else if (moves > 0) key = "bigcopilotlink_notify_move";
            else if (weeks > 0) key = "bigcopilotlink_notify_schedule";
            else return ws.RefreshAfterWrite();

            data["hired"] = hires.ToString(CultureInfo.InvariantCulture);
            data["moved"] = moves.ToString(CultureInfo.InvariantCulture);
            data["business"] = weekBusiness ?? "";
            return ws.Applied(key, data);
        }

        private static void Guard(string what, Action call)
        {
            try
            {
                call();
            }
            catch (Exception e)
            {
                LinkMod.LogWarn(what + " in a hire write failed: " + e.Message);
            }
        }

        public sealed class UndoState
        {
            internal int Day;
            internal int Hour;
            internal readonly List<HireUndo> Hires = new List<HireUndo>();
            internal readonly List<MoveUndo> Moves = new List<MoveUndo>();
            internal List<ScheduleWrite.UndoState> Sites = new List<ScheduleWrite.UndoState>();
            internal List<string> PrintsBefore = new List<string>();
            internal bool BonusFree;
            internal bool GrantedBonus;
        }

        internal sealed class HireUndo
        {
            internal string Id;
            internal EmployeeInstance Employee;
            internal string Name;
            internal WireAddress Target;
            internal string Business;
            internal float Wage;
            internal int CandidateIndex;
            internal CandidateInfo Info;
            internal int HoursLeft;
            internal Address AssignedBefore;
            internal int DayHired;
            internal int NextSickDay;
            internal bool HasComplaintData;
            internal int HoursUntilNextComplaint;
            internal int ComplaintDeadlineHours;
            internal bool IsComplaining;
            internal bool HasRival;
            internal AI.Employees.Complaint CurrentComplaint;
            internal AI.Employees.SalaryNegotiation.CandidateSalaryNegotiation Negotiation;
            internal bool NegotiationCompleted;
            internal bool NegotiationAccepted;
            internal int WorkedHoursToday;
            internal int WorkedHoursThisWeek;
            internal int WorkedDays;
            internal float Satisfaction;
            internal int AssignedWeeklyHours;
            internal List<BigAmbitions.DayNightCycle.DayOfWeekOrdered> AssignedWeeklyDays;
            internal List<string> AssignedWorkStationItems;
            internal object LastWorkedDay;
        }

        internal sealed class MoveUndo
        {
            internal string Id;
            internal EmployeeInstance Employee;
            internal string Name;
            internal WireAddress Target;
            internal Address Source;
            internal bool Drove;
            internal bool HadContract;
            internal bool TookVehicle;
            internal bool TookContract;
            internal string HrPlan;
        }

        private static readonly FieldInfo LastWorkedDayField =
            typeof(EmployeeInstance).GetField("lastWorkedDay", BindingFlags.Instance | BindingFlags.NonPublic);

        private static UndoState RecordUndo(List<Hired> hired, List<Moved> moved, List<SiteState> sites)
        {
            var game = SaveGameManager.Current;
            var undo = new UndoState { Day = game.Day, Hour = TimeHelper.CurrentHour };
            undo.BonusFree = hired.Count > 0 && !FirstBonusUsed(game);

            var drivers = Drivers();
            foreach (var m in moved)
            {
                undo.Moves.Add(new MoveUndo
                {
                    Id = m.Req.EmployeeId, Employee = m.Employee, Name = m.Name, Target = m.Req.To,
                    Source = m.Employee.assignedAddress,
                    Drove = drivers.Contains(m.Req.EmployeeId), HadContract = HasContract(m.Req.EmployeeId),
                    HrPlan = m.Employee.assignedHrManagerPlanId ?? ""
                });
            }

            foreach (var h in hired) undo.Hires.Add(Snapshot(h, game));

            var keys = new HashSet<string>(StringComparer.Ordinal);
            foreach (var site in sites)
            {
                if (site.Week == null || !keys.Add(Key(site.Req.Address))) continue;
                undo.Sites.Add(ScheduleWrite.Record(site.Reg, site.Req.Address, site.Week.Opens));
                undo.PrintsBefore.Add(ScheduleWrite.LivePrint(site.Reg));
            }
            foreach (var m in moved)
            {
                if (m.Source == null || m.ShiftsCleared == 0 || !keys.Add(Key(m.Req.From))) continue;
                undo.Sites.Add(ScheduleWrite.Record(m.Source, m.Req.From, new HashSet<int>()));
                undo.PrintsBefore.Add(ScheduleWrite.LivePrint(m.Source));
            }
            return undo;
        }

        private static HireUndo Snapshot(Hired h, GameInstance game)
        {
            var c = h.Candidate;
            var s = new HireUndo
            {
                Id = h.Req.CandidateId, Employee = c, Name = h.Name, Target = h.Req.Address,
                Business = h.Target.Reg != null ? h.Target.Reg.BusinessName : null, Wage = h.Wage,
                CandidateIndex = game.CandidateEmployeeInstances != null ? game.CandidateEmployeeInstances.IndexOf(c) : -1,
                Info = c.candidateInfo,
                HoursLeft = c.candidateInfo != null ? c.candidateInfo.hoursUntilExpiring : 0,
                AssignedBefore = c.assignedAddress,
                DayHired = c.dayHired,
                NextSickDay = c.nextSickDay,
                WorkedHoursToday = c.workedHoursToday,
                WorkedHoursThisWeek = c.workedHoursThisWeek,
                WorkedDays = c.workedDays,
                Satisfaction = c.satisfaction,
                AssignedWeeklyHours = c.assignedWeeklyHours,
                AssignedWeeklyDays = c.assignedWeeklyDays != null
                    ? new List<BigAmbitions.DayNightCycle.DayOfWeekOrdered>(c.assignedWeeklyDays) : null,
                AssignedWorkStationItems = c.assignedWorkStationItems != null ? new List<string>(c.assignedWorkStationItems) : null,
                LastWorkedDay = ReadLastWorkedDay(c)
            };

            var complaint = c.complaintData;
            if (complaint != null)
            {
                s.HasComplaintData = true;
                s.HoursUntilNextComplaint = complaint.hoursUntilNextComplaint;
                s.ComplaintDeadlineHours = complaint.complaintDeadlineHours;
                s.IsComplaining = complaint.isComplaining;
                s.HasRival = complaint.hasRival;
                s.CurrentComplaint = complaint.currentComplaint;
            }

            var negotiations = game.candidateSalaryNegotiations;
            if (negotiations != null) s.Negotiation = negotiations.Find(n => n != null && n.employeeInstance == c);
            if (s.Negotiation != null)
            {
                s.NegotiationCompleted = s.Negotiation.completed;
                s.NegotiationAccepted = s.Negotiation.accepted;
            }
            return s;
        }

        private static UndoState KeepUndo(UndoState undo)
        {
            var kept = new List<ScheduleWrite.UndoState>();
            for (var i = 0; i < undo.Sites.Count; i++)
            {
                var site = undo.Sites[i];
                var reg = WriteService.FindRegistration(site.Address);
                if (reg == null) continue;
                site.PrintAfter = ScheduleWrite.LivePrint(reg);
                if (site.PrintAfter != undo.PrintsBefore[i] || site.OpenedHours) kept.Add(site);
            }
            undo.Sites = kept;
            undo.PrintsBefore = null;
            undo.GrantedBonus = undo.BonusFree && FirstBonusUsed(SaveGameManager.Current);

            var drivers = Drivers();
            foreach (var m in undo.Moves)
            {
                m.TookVehicle = m.Drove && !drivers.Contains(m.Id);
                m.TookContract = m.HadContract && !HasContract(m.Id);
            }
            return undo;
        }

        private static HashSet<string> Drivers()
        {
            var ids = new HashSet<string>(StringComparer.Ordinal);
            var game = SaveGameManager.Current;
            if (game == null || game.BuildingRegistrations == null) return ids;
            foreach (var reg in game.BuildingRegistrations)
            {
                var warehouse = reg as Warehouse;
                if (warehouse == null || warehouse.vehicleSlots == null) continue;
                foreach (var slot in warehouse.vehicleSlots)
                    if (slot != null && !string.IsNullOrEmpty(slot.employeeDriverId)) ids.Add(slot.employeeDriverId);
            }
            return ids;
        }

        private const string FirstEmployeeBonus = "ba:happinessmodifier_first_employee";

        private static bool FirstBonusUsed(GameInstance game)
        {
            if (game == null) return true;
            if (game.gameVariables != null && game.gameVariables.disableHappiness) return true;
            return game.usedHappinessModifiers != null && game.usedHappinessModifiers.Contains(FirstEmployeeBonus);
        }

        private static bool HasContract(string employeeId)
        {
            var game = SaveGameManager.Current;
            if (game == null || game.importPartnerships == null) return false;
            return Buildings.Office.Headquarters.PurchasingAgentHelper.GetAssignedPlanForPurchasingAgent(employeeId) != null;
        }

        private static object ReadLastWorkedDay(EmployeeInstance e)
        {
            if (LastWorkedDayField == null) return null;
            try
            {
                return LastWorkedDayField.GetValue(e);
            }
            catch (Exception ex)
            {
                LinkMod.LogWarn("could not read lastWorkedDay: " + ex.Message);
                return null;
            }
        }

        private sealed class UndoneHire
        {
            public HireUndo H;
            public string Business;
            public int? HoursLeft;
        }

        private sealed class UndoneMove
        {
            public MoveUndo M;
            public string From;
            public string To;
            public int ShiftsCleared;
        }

        public static WriteAnswer Undo(WriteService ws, UndoState state, bool dryRun)
        {
            var blocked = WriteService.MyEmployeesOpen();
            if (blocked && !dryRun) return WriteService.CannotWrite("myemployees");

            var game = SaveGameManager.Current;
            var rows = new List<Row>();

            if (game.Day != state.Day) rows.Add(new Row { Scope = "day", Error = "changed" });

            var restoredKeys = new HashSet<string>(StringComparer.Ordinal);
            foreach (var site in state.Sites) restoredKeys.Add(Key(site.Address));

            var staff = new Dictionary<string, EmployeeInstance>(StringComparer.Ordinal);
            if (game.EmployeeInstances != null)
                foreach (var e in game.EmployeeInstances)
                    if (e != null && e.id != null && !staff.ContainsKey(e.id)) staff[e.id] = e;
            var candidates = Candidates();
            var drivers = Drivers();

            var moves = new List<UndoneMove>();
            foreach (var m in state.Moves)
            {
                var e = m.Employee;
                var targetReg = WriteService.FindRegistration(m.Target);
                EmployeeInstance live;
                var changed = !staff.TryGetValue(m.Id, out live) || !ReferenceEquals(live, e) || e.IsCandidate
                    || !WriteService.SameAddress(e.assignedAddress, new Address(m.Target.Street, m.Target.Number))
                    || e.IsTraining || e.isTrainingDay
                    || drivers.Contains(m.Id) || HasContract(m.Id) || m.TookVehicle || m.TookContract
                    || (!restoredKeys.Contains(Key(m.Target)) && ShiftsOf(targetReg, m.Id) > 0)
                    || (e.assignedHrManagerPlanId ?? "") != (m.HrPlan ?? "")
                    || !CanReturnTo(m.Source);
                if (changed)
                {
                    rows.Add(new Row { Scope = "move", Id = m.Id, Error = "changed" });
                    continue;
                }
                var sourceReg = WriteService.FindRegistration(m.Source);
                moves.Add(new UndoneMove
                {
                    M = m, From = targetReg != null ? targetReg.BusinessName : null,
                    To = sourceReg != null ? sourceReg.BusinessName : null,
                    ShiftsCleared = e.HasSkill(DriverSkill) ? 0 : ShiftsOf(targetReg, m.Id)
                });
            }

            var elapsed = Math.Max(0, TimeHelper.CurrentHour - state.Hour);
            var hires = new List<UndoneHire>();
            foreach (var h in state.Hires)
            {
                var e = h.Employee;
                var targetReg = WriteService.FindRegistration(h.Target);
                EmployeeInstance live;
                var changed = h.Info == null || !staff.TryGetValue(h.Id, out live) || !ReferenceEquals(live, e)
                    || e.IsCandidate || candidates.ContainsKey(h.Id)
                    || !WriteService.SameAddress(e.assignedAddress, new Address(h.Target.Street, h.Target.Number))
                    || e.IsTraining || e.isTrainingDay
                    || !string.IsNullOrEmpty(e.assignedHrManagerPlanId)
                    || e.isBeingReplaced || e.poached
                    || (e.complaintData != null && e.complaintData.isComplaining)
                    || drivers.Contains(h.Id) || HasContract(h.Id)
                    || Math.Abs(e.hourlyWage - h.Wage) > 0.005
                    || (!restoredKeys.Contains(Key(h.Target)) && ShiftsOf(targetReg, h.Id) > 0)
                    || state.GrantedBonus;
                if (changed)
                {
                    rows.Add(new Row { Scope = "hire", Id = h.Id, Error = "changed" });
                    continue;
                }
                var left = h.HoursLeft - elapsed;
                hires.Add(new UndoneHire
                {
                    H = h, Business = targetReg != null ? targetReg.BusinessName : h.Business,
                    HoursLeft = left > 0 ? left : (int?)null
                });
            }

            var calls = new ScheduleWrite.Assignments();
            foreach (var m in state.Moves)
            {
                calls.People[m.Id] = m.Employee;
                calls.Where[m.Id] = m.Source;
            }
            foreach (var h in state.Hires)
            {
                calls.People[h.Id] = h.Employee;
                calls.Where[h.Id] = null;
            }

            var restores = new List<ScheduleWrite.Restore>();
            var siteErrors = new List<string>();
            foreach (var site in state.Sites)
            {
                var reg = WriteService.FindRegistration(site.Address);
                var error = ScheduleWrite.UndoSiteError(reg, site, calls);
                if (error != null && error != "screen_open") error = "changed";
                if (error != null) rows.Add(new Row { Scope = "site", HasAddress = true, Address = site.Address, Error = error });
                restores.Add(ScheduleWrite.PrepareRestore(reg, site));
                siteErrors.Add(error);
            }

            var ok = rows.Count == 0 && !blocked;
            if (ok)
            {
                var targets = new Dictionary<string, Dictionary<string, object>>(StringComparer.Ordinal);
                foreach (var h in state.Hires)
                {
                    AddOwnership(targets, ModOwnership.Target(h.Target), true, false, false);
                    if (h.AssignedBefore != null && !string.IsNullOrEmpty(h.AssignedBefore.streetName))
                        AddOwnership(targets, ModOwnership.Target(new WireAddress(h.AssignedBefore.streetName, h.AssignedBefore.streetNumber)), true, false, false);
                }
                foreach (var m in state.Moves)
                {
                    AddOwnership(targets, ModOwnership.Target(m.Target), false, true, false);
                    if (m.Source != null && !string.IsNullOrEmpty(m.Source.streetName))
                        AddOwnership(targets, ModOwnership.Target(new WireAddress(m.Source.streetName, m.Source.streetNumber)), false, true, false);
                }
                foreach (var restore in restores)
                    AddOwnership(targets, ScheduleWrite.OwnershipTarget(restore.Reg, restore.State.Address, restore.Restored, false, restore.State), false, false, true);
                var refusal = ModOwnership.Check("hire", "undo", targets.Values);
                if (refusal.HasValue) return refusal.Value;
            }
            if (dryRun) return UndoAnswer(true, ok, blocked, null, hires, moves, restores, siteErrors, rows);
            if (rows.Count > 0) return Refused(rows);

            return ApplyUndo(ws, state, elapsed, hires, moves, restores, siteErrors, rows);
        }

        private static bool CanReturnTo(Address source)
        {
            if (source == null || string.IsNullOrEmpty(source.streetName)) return true;
            var reg = WriteService.FindRegistration(source);
            return reg != null && reg.RentedByPlayer && !string.IsNullOrEmpty(reg.BusinessName)
                && !string.IsNullOrEmpty(reg.businessTypeName) && reg.businessTypeName != EmptyType;
        }

        private static WriteAnswer ApplyUndo(WriteService ws, UndoState state, int elapsed, List<UndoneHire> hires,
            List<UndoneMove> moves, List<ScheduleWrite.Restore> restores, List<string> siteErrors, List<Row> rows)
        {
            var touched = new Dictionary<string, Address>(StringComparer.Ordinal);
            try
            {
                foreach (var r in restores)
                {
                    Touch(touched, r.State.Address);
                    ScheduleWrite.RestoreDays(r.State);
                }
                foreach (var m in moves)
                {
                    Touch(touched, m.M.Target);
                    if (m.M.Source != null) Touch(touched, new WireAddress(m.M.Source.streetName, m.M.Source.streetNumber));
                    MoveBack(m.M);
                }
                var ordered = new List<UndoneHire>(hires);
                ordered.Sort((a, b) => a.H.CandidateIndex.CompareTo(b.H.CandidateIndex));
                foreach (var h in ordered)
                {
                    Touch(touched, h.H.Target);
                    UnHire(h.H, elapsed);
                }
            }
            catch (Exception e)
            {
                LinkMod.LogError("a hire undo failed part way: " + e);
                ws.HireUndo = null;
                AfterUndo(ws, moves, restores, touched);
                ws.Applied("bigcopilotlink_notify_undo_hire", new Dictionary<string, string>());
                return WriteService.CannotWrite("other");
            }

            AfterUndo(ws, moves, restores, touched);
            ws.HireUndo = null;
            var stamp = ws.Applied("bigcopilotlink_notify_undo_hire", new Dictionary<string, string>());
            return UndoAnswer(false, true, false, stamp, hires, moves, restores, siteErrors, rows);
        }

        private static void Touch(Dictionary<string, Address> touched, WireAddress address)
        {
            var key = Key(address);
            if (!touched.ContainsKey(key)) touched[key] = new Address(address.Street, address.Number);
        }

        private static void AfterUndo(WriteService ws, List<UndoneMove> moves, List<ScheduleWrite.Restore> restores,
            Dictionary<string, Address> touched)
        {
            foreach (var r in restores)
            {
                var restore = r;
                if (restore.Reg != null) Guard("the calls after a restored week", () => ScheduleWrite.AfterRestore(restore));
            }

            foreach (var m in moves)
            {
                var e = m.M.Employee;
                if (m.M.Source == null) Guard("the bench to-do", () => e.AddTodoTask(TodoTaskType.EmployeeUnassigned, false));
            }

            foreach (var address in touched.Values)
            {
                var a = address;
                Guard("the fulfilled demand", () => CustomerDemandHelper.ReloadCachedFulfilled(a));
            }

            Guard("the MyEmployees badges", () =>
            {
                var uis = global::UI.UIs.Instance;
                if (uis == null) return;
                if (uis.smartphoneUI != null) uis.smartphoneUI.UpdateBadgeCount(AppName.MyEmployees, false);
                if (uis.fullMenu != null && uis.fullMenu.myEmployees != null) uis.fullMenu.myEmployees.UpdateBadge();
            });
            Guard("the to-do recheck", () =>
            {
                var uis = global::UI.UIs.Instance;
                if (uis != null && uis.tasksUI != null) uis.tasksUI.forceCheckForCompletedTodoTasks = true;
            });

            ForgetScheduleUndo(ws, new HashSet<string>(touched.Keys, StringComparer.Ordinal));
        }

        private static void MoveBack(MoveUndo m)
        {
            var employee = m.Employee;
            var target = employee.assignedAddress;
            Guard("unassigning from all shifts", () => Helpers.EmployeeHelper.UnassignEmployeeFromAllWorkshifts(employee));
            if (target != null) Guard("the fulfilled demand at the site left", () => CustomerDemandHelper.ReloadCachedFulfilled(target));
            if (m.Source != null) Guard("the fulfilled demand at the old site", () => CustomerDemandHelper.ReloadCachedFulfilled(m.Source));
            Guard("the to-do", () => employee.AddTodoTask(
                employee.IsAssignedToAnyBusiness() ? TodoTaskType.EmployeeIdle : TodoTaskType.EmployeeUnassigned, true));
            employee.assignedAddress = m.Source;
        }

        private static void UnHire(HireUndo h, int elapsed)
        {
            var game = SaveGameManager.Current;
            var e = h.Employee;
            game.EmployeeInstances.Remove(e);
            ClearTodos(h.Id);

            e.assignedAddress = h.AssignedBefore;
            e.dayHired = h.DayHired;
            e.nextSickDay = h.NextSickDay;
            if (h.HasComplaintData && e.complaintData != null)
            {
                e.complaintData.hoursUntilNextComplaint = h.HoursUntilNextComplaint;
                e.complaintData.complaintDeadlineHours = h.ComplaintDeadlineHours;
                e.complaintData.isComplaining = h.IsComplaining;
                e.complaintData.hasRival = h.HasRival;
                e.complaintData.currentComplaint = h.CurrentComplaint;
            }
            e.workedHoursToday = h.WorkedHoursToday;
            e.workedHoursThisWeek = h.WorkedHoursThisWeek;
            e.workedDays = h.WorkedDays;
            e.satisfaction = h.Satisfaction;
            e.assignedWeeklyHours = h.AssignedWeeklyHours;
            e.assignedWeeklyDays = h.AssignedWeeklyDays != null
                ? new List<BigAmbitions.DayNightCycle.DayOfWeekOrdered>(h.AssignedWeeklyDays) : null;
            e.assignedWorkStationItems = h.AssignedWorkStationItems != null ? new List<string>(h.AssignedWorkStationItems) : null;
            if (LastWorkedDayField != null && h.LastWorkedDay != null)
                Guard("lastWorkedDay", () => LastWorkedDayField.SetValue(e, h.LastWorkedDay));

            e.candidateInfo = h.Info;
            var left = h.HoursLeft - elapsed;
            var dictionary = Helpers.EmployeeHelper.EmployeeInstancesDictionary;
            if (left <= 0 || h.Info == null)
            {
                if (dictionary != null) dictionary.Remove(h.Id);
                return;
            }

            h.Info.hoursUntilExpiring = left;
            var list = game.CandidateEmployeeInstances;
            var at = Math.Max(0, Math.Min(h.CandidateIndex, list.Count));
            list.Insert(at, e);
            if (dictionary != null && !dictionary.ContainsKey(h.Id)) dictionary[h.Id] = e;
            if (h.Negotiation != null)
            {
                h.Negotiation.completed = h.NegotiationCompleted;
                h.Negotiation.accepted = h.NegotiationAccepted;
            }
        }

        private static void ClearTodos(string employeeId)
        {
            var tasks = SaveGameManager.Current.TodoTasks;
            if (tasks == null) return;
            var found = tasks.FindAll(t => t != null && t.employeeId == employeeId);
            if (found.Count == 0) return;
            Guard("the to-dos on screen", () =>
            {
                var uis = global::UI.UIs.Instance;
                if (uis != null && uis.tasksUI != null) uis.tasksUI.InstantlyCompleteListOfTasks(found);
            });
            tasks.RemoveAll(t => t != null && t.employeeId == employeeId);
        }

        private static WriteAnswer UndoAnswer(bool dryRun, bool ok, bool blocked, string stamp, List<UndoneHire> hires,
            List<UndoneMove> moves, List<ScheduleWrite.Restore> restores, List<string> siteErrors, List<Row> rows)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("ok", ok);
            w.Prop("kind", "hire");
            w.Prop("dryRun", dryRun);
            w.Prop("undo", true);
            if (stamp != null) w.Prop("stamp", stamp);
            if (blocked) w.Prop("blocked", "myemployees");

            var wageAdded = 0.0;
            w.BeginArray("hired");
            foreach (var h in hires)
            {
                w.BeginObject();
                w.Prop("candidateId", h.H.Id);
                w.Prop("name", h.H.Name);
                w.Prop("business", h.Business);
                w.Prop("wage", Math.Round((double)h.H.Wage, 2));
                if (h.HoursLeft.HasValue) w.Prop("hoursLeft", h.HoursLeft.Value);
                else w.PropNull("hoursLeft");
                w.EndObject();
                wageAdded -= Math.Round((double)h.H.Wage, 2);
            }
            w.EndArray();

            w.BeginArray("moved");
            foreach (var m in moves)
            {
                w.BeginObject();
                w.Prop("employeeId", m.M.Id);
                w.Prop("name", m.M.Name);
                w.Prop("from", m.From);
                w.Prop("to", m.To);
                w.Prop("shiftsCleared", m.ShiftsCleared);
                w.EndObject();
            }
            w.EndArray();

            w.BeginArray("skipped");
            w.EndArray();

            w.BeginArray("sites");
            for (var i = 0; i < restores.Count; i++)
            {
                var r = restores[i];
                w.BeginObject();
                WriteService.WriteAddress(w, "address", r.State.Address.Street, r.State.Address.Number);
                w.Prop("business", r.Reg != null ? r.Reg.BusinessName : null);
                ScheduleWrite.WriteRestore(w, r);
                w.Prop("siteError", siteErrors[i]);
                w.EndObject();
            }
            w.EndArray();

            w.Prop("wageAdded", Math.Round(wageAdded, 2));
            WriteRows(w, rows);
            w.EndObject();
            return new WriteAnswer(200, w.ToString());
        }


        private static WriteAnswer Answer(bool dryRun, bool ok, bool blocked, string stamp, List<Hired> hired, List<Moved> moved,
            List<Skipped> skipped, List<SiteState> sites, HashSet<string> away, List<Row> rows)
        {
            return Answer(dryRun, ok, blocked, stamp, hired, moved, skipped, sites, away, rows, null);
        }

        private static WriteAnswer Answer(bool dryRun, bool ok, bool blocked, string stamp, List<Hired> hired, List<Moved> moved,
            List<Skipped> skipped, List<SiteState> sites, HashSet<string> away, List<Row> rows, bool? undoable)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("ok", ok);
            w.Prop("kind", "hire");
            w.Prop("dryRun", dryRun);
            if (stamp != null) w.Prop("stamp", stamp);
            if (undoable.HasValue) w.Prop("undoable", undoable.Value);
            if (blocked) w.Prop("blocked", "myemployees");

            var wageAdded = 0.0;
            w.BeginArray("hired");
            foreach (var h in hired)
            {
                w.BeginObject();
                w.Prop("candidateId", h.Req.CandidateId);
                w.Prop("name", h.Name);
                w.Prop("business", h.Target.Reg != null ? h.Target.Reg.BusinessName : null);
                w.Prop("wage", Math.Round((double)h.Wage, 2));
                if (h.HoursLeft.HasValue) w.Prop("hoursLeft", h.HoursLeft.Value);
                else w.PropNull("hoursLeft");
                w.EndObject();
                wageAdded += Math.Round((double)h.Wage, 2);
            }
            w.EndArray();

            w.BeginArray("moved");
            foreach (var m in moved)
            {
                w.BeginObject();
                w.Prop("employeeId", m.Req.EmployeeId);
                w.Prop("name", m.Name);
                w.Prop("from", m.Source != null ? m.Source.BusinessName : null);
                w.Prop("to", m.Target.Reg != null ? m.Target.Reg.BusinessName : null);
                w.Prop("shiftsCleared", m.ShiftsCleared);
                w.EndObject();
            }
            w.EndArray();

            w.BeginArray("skipped");
            foreach (var s in skipped)
            {
                w.BeginObject();
                w.Prop("candidateId", s.CandidateId);
                w.Prop("name", s.Name);
                w.Prop("reason", "gone");
                w.Prop("hoursDropped", s.HoursDropped);
                w.EndObject();
            }
            w.EndArray();

            w.BeginArray("sites");
            foreach (var site in sites)
            {
                w.BeginObject();
                WriteService.WriteAddress(w, "address", site.Req.Address.Street, site.Req.Address.Number);
                w.Prop("business", site.Reg != null ? site.Reg.BusinessName : null);
                if (site.Week != null)
                {
                    ScheduleWrite.WriteWeek(w, site.Week, site.Error == null && !site.Week.Failed, away);
                }
                else
                {
                    w.PropNull("before");
                    w.PropNull("after");
                    w.Prop("removed", 0);
                    w.Prop("added", 0);
                    w.Prop("openedHours", false);
                    w.BeginArray("leftWithout");
                    w.EndArray();
                    w.BeginArray("warnings");
                    w.EndArray();
                }
                w.Prop("siteError", site.Error);
                w.EndObject();
            }
            w.EndArray();

            w.Prop("wageAdded", Math.Round(wageAdded, 2));
            WriteRows(w, rows);
            w.EndObject();
            return new WriteAnswer(200, w.ToString());
        }

        private static WriteAnswer Refused(List<Row> rows)
        {
            var w = new JsonWriter();
            w.BeginObject();
            w.Prop("error", rows.Exists(r => r.Error == "changed") ? "changed" : "refused");
            WriteRows(w, rows);
            w.EndObject();
            return new WriteAnswer(409, w.ToString());
        }

        private static void WriteRows(JsonWriter w, List<Row> rows)
        {
            w.BeginArray("rows");
            foreach (var r in rows)
            {
                w.BeginObject();
                w.Prop("scope", r.Scope);
                if (r.Id != null) w.Prop("id", r.Id);
                if (r.HasAddress) WriteService.WriteAddress(w, "address", r.Address.Street, r.Address.Number);
                if (r.HasShift)
                {
                    w.Prop("d", r.D);
                    w.Prop("i", r.I);
                }
                w.Prop("error", r.Error);
                w.EndObject();
            }
            w.EndArray();
        }
    }
}
