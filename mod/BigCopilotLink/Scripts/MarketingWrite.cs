using System;
using System.Collections.Generic;

namespace BigCopilotLink
{
    public static class MarketingWrite
    {
        private const string EmptyBusinessType = "ba:businesstype_empty";
        private const string NewMarketingEvent = "ba:gameevent_newmarketing";

        internal static readonly string[] TypeNames =
        {
            "SmallInternet", "MediumInternet", "LargeInternet", "SmallBillboard", "MediumBillboard", "LargeBillboard"
        };

        public sealed class Request
        {
            public readonly List<Site> Sites = new List<Site>();
            public string ExpectCharacter;
            public string ExpectCompany;
        }

        public sealed class Site
        {
            public double? ExpectedCost;
            public int? ExpectedMarketing;
            public int? ExpectedPromotion;
            public WireAddress Address;
            public readonly HashSet<int> On = new HashSet<int>();
            public readonly HashSet<int> Was = new HashSet<int>();
        }

        public sealed class UndoState
        {
            public readonly List<Flip> Flips = new List<Flip>();
        }

        public sealed class Flip
        {
            public WireAddress Site;
            public WireAddress Agency;
            public int Type;
            public bool Before;
            public bool After;
        }

        private sealed class Agency
        {
            public Buildings.Building Building;
            public WireAddress Address;
            public List<int> Types;
        }

        private sealed class AgencyCheck
        {
            public WireAddress Address;
            public string Name;
            public string Error;
            public int[] Opens;
        }

        private sealed class Entry
        {
            public Entities.MarketingCampaign Campaign;
            public WireAddress Agency;
            public int Type;
            public bool Was;
            public bool Now;
        }

        private sealed class Row
        {
            public WireAddress Address;
            public BuildingRegistration Registration;
            public string Business;
            public string Error;
            public AgencyCheck Blocked;
            public readonly List<KeyValuePair<int, AgencyCheck>> Waiting = new List<KeyValuePair<int, AgencyCheck>>();
            public readonly List<Entry> Entries = new List<Entry>();
            public readonly List<int> Added = new List<int>();
            public List<int> BeforeOn = new List<int>();
            public float BeforeCost;
            public int[] BeforePromotion;
            public float AfterCost;
            public int[] AfterPromotion;
        }

        public static Request Parse(Dictionary<string, object> root)
        {
            var req = new Request();
            var expect = JsonReader.Get(root, "expect");
            if (expect != null)
            {
                var guard = JsonReader.Obj(expect, "body.expect");
                req.ExpectCharacter = JsonReader.Str(guard, "character", "body.expect", false);
                req.ExpectCompany = JsonReader.Str(guard, "company", "body.expect", false);
            }
            var seen = new HashSet<string>(StringComparer.Ordinal);
            var sites = JsonReader.Arr(JsonReader.Get(root, "sites"), "body.sites");
            for (var i = 0; i < sites.Count; i++)
            {
                var path = "body.sites[" + i + "]";
                var obj = JsonReader.Obj(sites[i], path);
                var site = new Site { Address = WriteService.ParseAddress(obj, "address", path) };
                ParseTypes(obj, "on", path, site.On);
                ParseTypes(obj, "was", path, site.Was);
                var prediction = JsonReader.Get(obj, "prediction");
                if (prediction != null)
                {
                    var expected = JsonReader.Obj(prediction, path + ".prediction");
                    var cost = JsonReader.Num(expected, "dailyCost", path + ".prediction");
                    var marketing = JsonReader.Num(expected, "marketing", path + ".prediction");
                    var promotion = JsonReader.Num(expected, "total", path + ".prediction");
                    if (cost < 0 || !JsonReader.IsWhole(marketing, 0, 100) || !JsonReader.IsWhole(promotion, 0, 100))
                        throw new BadRequestException(path + ".prediction has invalid values");
                    site.ExpectedCost = cost;
                    site.ExpectedMarketing = (int)marketing;
                    site.ExpectedPromotion = (int)promotion;
                }
                if (!seen.Add(site.Address.Street + "|" + site.Address.Number))
                    throw new BadRequestException(path + ".address repeats a site");
                req.Sites.Add(site);
            }
            return req;
        }

        private static void ParseTypes(Dictionary<string, object> obj, string key, string path, HashSet<int> into)
        {
            var list = JsonReader.Arr(JsonReader.Get(obj, key), path + "." + key);
            for (var j = 0; j < list.Count; j++)
            {
                var name = list[j] as string;
                var id = name == null ? -1 : Array.IndexOf(TypeNames, name);
                if (id < 0) throw new BadRequestException(path + "." + key + "[" + j + "] must be a marketing type name");
                into.Add(id);
            }
        }

        public static WriteAnswer Run(WriteService ws, Request req, bool dryRun)
        {
            if (!BuildingFacts.MarketingSupported())
                return Answer(req.Sites.ConvertAll(site => new Row { Address = site.Address, Error = "changed" }),
                    dryRun, true, false, null);
            var game = SaveGameManager.Current;
            var otherSave =
                (req.ExpectCharacter != null && !string.Equals(req.ExpectCharacter, game.characterId ?? "", StringComparison.Ordinal)) ||
                (req.ExpectCompany != null && !string.Equals(req.ExpectCompany, game.SaveGameName ?? "", StringComparison.Ordinal));
            var agencies = Agencies();
            var checks = new Dictionary<string, AgencyCheck>(StringComparer.Ordinal);
            var rows = new List<Row>();
            var failed = false;

            foreach (var site in req.Sites)
            {
                var row = new Row { Address = site.Address };
                rows.Add(row);
                if (otherSave)
                {
                    row.Error = "changed";
                    failed = true;
                    continue;
                }
                row.Error = CheckSite(row, site, agencies);
                if (row.Error == null) row.Error = Plan(row, site.On, agencies, checks);
                if (row.Error == null && site.ExpectedCost.HasValue &&
                    (Math.Abs(Math.Round((double)row.AfterCost, 2) - site.ExpectedCost.Value) > 0.005 ||
                     row.AfterPromotion == null || row.AfterPromotion[1] != site.ExpectedMarketing.Value ||
                     row.AfterPromotion[2] != site.ExpectedPromotion.Value)) row.Error = "changed";
                if (row.Error != null) failed = true;
            }

            if (dryRun || failed) return Answer(rows, dryRun, failed, false, null);

            var undo = new UndoState();
            var turnedOn = false;
            var touched = new List<Row>();
            foreach (var row in rows)
            {
                var reg = row.Registration;
                if (reg.marketingCampaigns == null) reg.marketingCampaigns = new List<Entities.MarketingCampaign>();
                var changed = row.Added.Count > 0;
                foreach (var e in row.Entries)
                {
                    if (e.Campaign == null)
                    {
                        e.Campaign = new Entities.MarketingCampaign
                        {
                            agencyAddress = new Address(e.Agency.Street, e.Agency.Number),
                            marketingTypeName = (Entities.MarketingTypeName)e.Type,
                            enabled = e.Now
                        };
                        reg.marketingCampaigns.Add(e.Campaign);
                    }
                    else e.Campaign.enabled = e.Now;
                    if (e.Was == e.Now) continue;
                    changed = true;
                    if (e.Now) turnedOn = true;
                    undo.Flips.Add(new Flip { Site = row.Address, Agency = e.Agency, Type = e.Type, Before = e.Was, After = e.Now });
                }
                AfterChange(row);
                if (changed) touched.Add(row);
            }
            if (turnedOn) Fire(NewMarketingEvent);
            ws.MarketingUndo = undo.Flips.Count > 0 ? undo : null;

            string stamp;
            if (touched.Count > 0)
            {
                var business = touched.Count == 1 ? touched[0].Business : WriteService.Count(touched.Count, "business", "businesses");
                stamp = ws.Applied("bigcopilotlink_notify_marketing", business);
            }
            else stamp = ws.RefreshAfterWrite();
            return Answer(rows, false, false, false, stamp);
        }

        public static WriteAnswer Undo(WriteService ws, UndoState state, bool dryRun)
        {
            if (!BuildingFacts.MarketingSupported())
            {
                var refused = new List<Row>();
                foreach (var flip in state.Flips)
                    if (!refused.Exists(row => row.Address.Is(flip.Site.Street, flip.Site.Number)))
                        refused.Add(new Row { Address = flip.Site, Error = "changed" });
                return Answer(refused, dryRun, true, true, null);
            }
            var rows = new List<Row>();
            var changed = false;
            foreach (var flip in state.Flips)
            {
                var row = rows.Find(r => r.Address.Is(flip.Site.Street, flip.Site.Number));
                if (row == null)
                {
                    row = new Row { Address = flip.Site, Registration = WriteService.FindRegistration(flip.Site) };
                    rows.Add(row);
                    if (row.Registration == null)
                    {
                        row.Error = "changed";
                        changed = true;
                        continue;
                    }
                    row.Business = row.Registration.BusinessName;
                    ReadBefore(row);
                    foreach (var c in Campaigns(row.Registration))
                        row.Entries.Add(new Entry { Campaign = c, Agency = Wire(c.agencyAddress), Type = (int)c.marketingTypeName, Was = c.enabled, Now = c.enabled });
                }
                if (row.Error != null) continue;
                var entry = row.Entries.Find(e => e.Type == flip.Type && e.Agency.Is(flip.Agency.Street, flip.Agency.Number));
                if (entry == null || entry.Was != flip.After)
                {
                    row.Error = "changed";
                    changed = true;
                    continue;
                }
                entry.Now = flip.Before;
            }
            foreach (var row in rows)
            {
                if (row.Error != null) continue;
                row.AfterCost = Cost(row.Entries);
                row.AfterPromotion = Predict(row.Registration, Running(row.Entries));
            }

            if (dryRun || changed) return Answer(rows, dryRun, changed, true, null);

            foreach (var row in rows)
            {
                foreach (var e in row.Entries) e.Campaign.enabled = e.Now;
                AfterChange(row);
            }
            ws.MarketingUndo = null;

            var business = rows.Count == 1 ? rows[0].Business : WriteService.Count(rows.Count, "business", "businesses");
            var stamp = ws.Applied("bigcopilotlink_notify_undo_marketing", business);
            return Answer(rows, false, false, true, stamp);
        }

        private static string CheckSite(Row row, Site site, List<Agency> agencies)
        {
            var reg = WriteService.FindRegistration(row.Address);
            if (reg == null) return "not_found";
            row.Registration = reg;
            row.Business = reg.BusinessName;
            ReadBefore(row);
            var running = new HashSet<int>(row.BeforeOn);
            if (!running.SetEquals(site.Was)) return "changed";
            if (!reg.RentedByPlayer) return "not_rented";
            if (string.IsNullOrEmpty(reg.BusinessName) || string.IsNullOrEmpty(reg.businessTypeName) || reg.businessTypeName == EmptyBusinessType)
                return "no_business";
            if (!HasPromotion(reg)) return "no_promotion";
            foreach (var type in site.On)
                if (AgencyFor(agencies, type) == null) return "no_agency";
            return null;
        }

        private static string Plan(Row row, HashSet<int> on, List<Agency> agencies, Dictionary<string, AgencyCheck> checks)
        {
            var existing = Campaigns(row.Registration);
            for (var type = 0; type < TypeNames.Length; type++)
            {
                var mine = existing.FindAll(c => (int)c.marketingTypeName == type);
                if (mine.Count == 0)
                {
                    var usable = agencies.Find(a => a.Types.Contains(type) && Check(a.Address, agencies, checks).Error == null);
                    var agency = on.Contains(type) ? usable ?? AgencyFor(agencies, type) : usable;
                    if (agency == null)
                    {
                        var seller = AgencyFor(agencies, type);
                        if (seller != null) row.Waiting.Add(new KeyValuePair<int, AgencyCheck>(type, Check(seller.Address, agencies, checks)));
                        continue;
                    }
                    row.Entries.Add(new Entry { Agency = agency.Address, Type = type, Was = false, Now = on.Contains(type) });
                    row.Added.Add(type);
                    continue;
                }
                var keep = mine.Find(c => c.enabled) ?? mine[0];
                foreach (var c in mine)
                    row.Entries.Add(new Entry { Campaign = c, Agency = Wire(c.agencyAddress), Type = type, Was = c.enabled, Now = c == keep && on.Contains(type) });
            }
            foreach (var c in existing)
            {
                var t = (int)c.marketingTypeName;
                if (t < 0 || t >= TypeNames.Length)
                    row.Entries.Add(new Entry { Campaign = c, Agency = Wire(c.agencyAddress), Type = t, Was = c.enabled, Now = c.enabled });
            }
            var error = CheckChanges(row, agencies, checks);
            if (error != null) return error;
            row.AfterCost = Cost(row.Entries);
            row.AfterPromotion = Predict(row.Registration, Running(row.Entries));
            return null;
        }

        private static string CheckChanges(Row row, List<Agency> agencies, Dictionary<string, AgencyCheck> checks)
        {
            var entries = new List<Entry>(row.Entries);
            entries.Sort((a, b) => a.Type.CompareTo(b.Type));
            foreach (var e in entries)
            {
                if (e.Campaign != null) continue;
                var check = Check(e.Agency, agencies, checks);
                if (check.Error == null) continue;
                row.Blocked = check;
                return check.Error;
            }
            return null;
        }

        private static List<Entities.MarketingCampaign> Campaigns(BuildingRegistration reg)
        {
            var list = new List<Entities.MarketingCampaign>();
            if (reg.marketingCampaigns == null) return list;
            foreach (var c in reg.marketingCampaigns) if (c != null) list.Add(c);
            return list;
        }

        private static void ReadBefore(Row row)
        {
            var running = new SortedSet<int>();
            foreach (var c in Campaigns(row.Registration))
                if (c.enabled) running.Add((int)c.marketingTypeName);
            row.BeforeOn = new List<int>(running);
            try
            {
                row.BeforeCost = row.Registration.GetDailyMarketingExpenses();
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("GetDailyMarketingExpenses failed: " + e.Message);
            }
            row.BeforePromotion = Snapshot(row.Registration.promotion);
        }

        private static int[] Snapshot(Promotion promotion)
        {
            return promotion == null ? null : new[] { promotion.trafficIndex, promotion.marketing, promotion.total };
        }

        private static HashSet<int> Running(List<Entry> entries)
        {
            var on = new HashSet<int>();
            foreach (var e in entries) if (e.Now) on.Add(e.Type);
            return on;
        }

        private static float Cost(List<Entry> entries)
        {
            var sum = 0f;
            foreach (var e in entries)
            {
                if (!e.Now || e.Type < 0 || e.Type >= TypeNames.Length) continue;
                var settings = Entities.MarketingTypeSettings.Get((Entities.MarketingTypeName)e.Type);
                if (settings != null) sum += settings.pricePerDay;
            }
            return sum;
        }

        private static List<Agency> Agencies()
        {
            var list = new List<Agency>();
            var all = Helpers.BuildingHelper.allBuildings;
            if (all == null) return list;
            foreach (var b in all)
            {
                if (b == null || b.SpecialService == null) continue;
                var settings = b.SpecialService.settings as Buildings.MarketingAgencySettings;
                if (settings == null || settings.marketingTypesAvailable == null) continue;
                var types = new List<int>();
                foreach (var t in settings.marketingTypesAvailable) types.Add((int)t);
                list.Add(new Agency { Building = b, Address = new WireAddress(b.StreetName, b.StreetNumber), Types = types });
            }
            return list;
        }

        private static Agency AgencyFor(List<Agency> agencies, int type)
        {
            return agencies.Find(a => a.Types.Contains(type));
        }

        private static AgencyCheck Check(WireAddress address, List<Agency> agencies, Dictionary<string, AgencyCheck> checks)
        {
            var key = address.Street + "|" + address.Number;
            AgencyCheck check;
            if (checks.TryGetValue(key, out check)) return check;
            var reg = WriteService.FindRegistration(address);
            var agency = agencies.Find(a => a.Address.Is(address.Street, address.Number));
            check = new AgencyCheck { Address = address };
            if (reg != null && !string.IsNullOrEmpty(reg.BusinessName)) check.Name = reg.BusinessName;
            else if (agency != null) check.Name = agency.Building.SpecialService.businessName;
            if (!IsContact(address)) check.Error = "no_contact";
            else if (reg == null || !Helpers.BusinessHelper.IsBusinessOpen(reg, -1))
            {
                check.Error = "agency_closed";
                check.Opens = reg != null ? NextOpening(reg) : null;
            }
            checks[key] = check;
            return check;
        }

        private static bool IsContact(WireAddress address)
        {
            var contacts = SaveGameManager.Current.Contacts;
            if (contacts == null) return false;
            return contacts.Exists(c => c != null && !string.IsNullOrEmpty(c.streetName) && address.Is(c.streetName, c.streetNumber));
        }

        private static int[] NextOpening(BuildingRegistration reg)
        {
            if (reg.temporarilyClosed || reg.scheduleDays == null) return null;
            var day = TimeHelper.CurrentDay;
            var hour = SaveGameManager.Current.Hour;
            for (var step = 1; step <= 8 * 24; step++)
            {
                var d = day + (hour + step) / 24;
                var h = (hour + step) % 24;
                var weekday = TimeHelper.GetDayOfWeek(d);
                var today = reg.scheduleDays.Find(x => x != null && x.day == weekday);
                if (today == null || !today.isOpen || today.openingHourSlots == null) continue;
                if (today.openingHourSlots.Exists(slot => slot != null && h >= slot.startingHour && h < slot.endingHour))
                    return new[] { d, h };
            }
            return null;
        }

        private static bool HasPromotion(BuildingRegistration reg)
        {
            if (!reg.HasValidAddress) return false;
            var building = Helpers.BuildingHelper.GetBuilding(reg.Address);
            if (building == null) return false;
            var data = Buildings.BuildingTypeHelper.GetData(building);
            return data != null && data.HasTag(BigAmbitions.Tags.TagRef.Buildingtypetag.hasmarketingpromotion);
        }

        private static int[] Predict(BuildingRegistration reg, HashSet<int> on)
        {
            try
            {
                var building = Helpers.BuildingHelper.GetBuilding(reg.Address);
                if (building == null) return null;
                var efficiency = 0f;
                var size = Buildings.BuildingSizeHelper.GetData(building);
                if (size != null && size.GetCustomerCapacity(building.BuildingType, building.BuildingVersion) != 0)
                {
                    var reach = 0f;
                    foreach (var type in on)
                    {
                        var settings = Entities.MarketingTypeSettings.Get((Entities.MarketingTypeName)type);
                        if (settings != null) reach += settings.sqmReach;
                    }
                    var multiplier = Buildings.BuildingTypeHelper.GetData(building.BuildingType).marketingReachMultiplier;
                    var sqm = Buildings.BuildingSizeHelper.GetData(building.BuildingSize).squareMeters;
                    efficiency = UnityEngine.Mathf.Min(reach * multiplier / sqm, 1f) * 100f;
                }
                var marketing = UnityEngine.Mathf.RoundToInt(efficiency);
                var strength = NeighborhoodHelper.GetData(building.Neighbourhood).marketingStrength;
                var total = Math.Min(UnityEngine.Mathf.RoundToInt(building.trafficIndex + marketing * strength), 100);
                return new[] { building.trafficIndex, marketing, total };
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("could not work out the promotion for a marketing write: " + e.Message);
                return null;
            }
        }

        private static void AfterChange(Row row)
        {
            try
            {
                Helpers.BusinessHelper.UpdatePromotion(row.Registration);
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("UpdatePromotion after a marketing write failed: " + e.Message);
            }
            try
            {
                row.AfterCost = row.Registration.GetDailyMarketingExpenses();
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("GetDailyMarketingExpenses failed: " + e.Message);
            }
            row.AfterPromotion = Snapshot(row.Registration.promotion);
        }

        private static void Fire(string gameEvent)
        {
            try
            {
                global::GameEvent.Invoke(gameEvent);
            }
            catch (Exception e)
            {
                LinkMod.LogWarn("the new-marketing event failed: " + e.Message);
            }
        }

        private static WireAddress Wire(Address address)
        {
            return address == null ? new WireAddress("", 0) : new WireAddress(address.streetName ?? "", address.streetNumber);
        }

        private static string Name(int type)
        {
            return type >= 0 && type < TypeNames.Length ? TypeNames[type] : type.ToString(System.Globalization.CultureInfo.InvariantCulture);
        }

        private static WriteAnswer Answer(List<Row> rows, bool dryRun, bool failed, bool undo, string stamp)
        {
            var anyChanged = rows.Exists(r => r.Error == "changed");
            var w = new JsonWriter();
            w.BeginObject();
            var status = 200;
            if (failed && !dryRun)
            {
                status = 409;
                w.Prop("error", anyChanged ? "changed" : "refused");
            }
            w.Prop("ok", !failed);
            w.Prop("kind", "marketing");
            w.Prop("dryRun", dryRun);
            if (undo) w.Prop("undo", true);
            if (stamp != null) w.Prop("stamp", stamp);

            w.BeginArray("rows");
            foreach (var row in rows) WriteRow(w, row);
            w.EndArray();
            w.EndObject();
            return new WriteAnswer(status, w.ToString());
        }

        private static void WriteRow(JsonWriter w, Row row)
        {
            var planned = row.Error == null;
            var afterOn = new List<int>();
            if (planned)
            {
                var running = new SortedSet<int>(Running(row.Entries));
                afterOn.AddRange(running);
            }
            else afterOn.AddRange(row.BeforeOn);

            w.BeginObject();
            WriteService.WriteAddress(w, "address", row.Address.Street, row.Address.Number);
            w.Prop("business", row.Business);
            if (row.Registration == null) w.PropNull("before");
            else
            {
                w.BeginObject("before");
                Types(w, "on", row.BeforeOn);
                w.Prop("dailyCost", Math.Round((double)row.BeforeCost, 2));
                WritePromotion(w, row.BeforePromotion);
                w.EndObject();
            }
            Types(w, "on", row.Registration == null ? new List<int>() : afterOn);
            w.Prop("dailyCost", Math.Round((double)(planned ? row.AfterCost : row.BeforeCost), 2));
            WritePromotion(w, planned ? row.AfterPromotion : row.BeforePromotion);
            Types(w, "turnedOn", planned ? afterOn.FindAll(t => !row.BeforeOn.Contains(t)) : new List<int>());
            Types(w, "turnedOff", planned ? row.BeforeOn.FindAll(t => !afterOn.Contains(t)) : new List<int>());
            Types(w, "entriesAdded", planned ? row.Added : new List<int>());

            w.BeginArray("campaigns");
            if (planned)
            {
                var entries = new List<Entry>(row.Entries);
                var order = new Dictionary<Entry, int>();
                for (var i = 0; i < entries.Count; i++) order[entries[i]] = i;
                entries.Sort((a, b) => a.Type != b.Type ? a.Type.CompareTo(b.Type) : order[a].CompareTo(order[b]));
                foreach (var e in entries)
                {
                    w.BeginObject();
                    w.Prop("type", Name(e.Type));
                    WriteService.WriteAddress(w, "agency", e.Agency.Street, e.Agency.Number);
                    w.Prop("enabled", e.Now);
                    w.EndObject();
                }
            }
            w.EndArray();
            w.BeginArray("waiting");
            if (planned)
            {
                foreach (var pair in row.Waiting)
                {
                    w.BeginObject();
                    w.Prop("type", Name(pair.Key));
                    WriteAgency(w, pair.Value);
                    w.EndObject();
                }
            }
            w.EndArray();
            w.Prop("error", row.Error);
            if (row.Blocked == null)
            {
                w.PropNull("agency");
                w.PropNull("opens");
            }
            else WriteAgency(w, row.Blocked);
            w.EndObject();
        }

        private static void WriteAgency(JsonWriter w, AgencyCheck check)
        {
            w.BeginObject("agency");
            w.Prop("name", check.Name);
            WriteService.WriteAddress(w, "address", check.Address.Street, check.Address.Number);
            w.EndObject();
            if (check.Opens == null) w.PropNull("opens");
            else
            {
                w.BeginObject("opens");
                w.Prop("day", check.Opens[0]);
                w.Prop("hour", check.Opens[1]);
                w.EndObject();
            }
        }

        private static void Types(JsonWriter w, string key, List<int> types)
        {
            w.BeginArray(key);
            foreach (var t in types) w.Value(Name(t));
            w.EndArray();
        }

        private static void WritePromotion(JsonWriter w, int[] promotion)
        {
            if (promotion == null)
            {
                w.PropNull("promotion");
                return;
            }
            w.BeginObject("promotion");
            w.Prop("trafficIndex", promotion[0]);
            w.Prop("marketing", promotion[1]);
            w.Prop("total", promotion[2]);
            w.EndObject();
        }
    }
}
