const MAP_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m3 5 6-2 6 2 6-2v16l-6 2-6-2-6 2zM9 3v16M15 5v16"></path><circle cx="12" cy="10" r="2"></circle></svg>';
ICON.map = MAP_ICON;
ICON.search = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5"></circle><path d="m20 20-4.2-4.2"></path></svg>';
ICON.x = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"></path></svg>';
ICON.full = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"></path></svg>';
ICON.home = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 11l8-7 8 7v9a1 1 0 0 1-1 1h-4v-6h-6v6H5a1 1 0 0 1-1-1z"></path></svg>';
ICON.pin = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 21s-6-5.5-6-11a6 6 0 0 1 12 0c0 5.5-6 11-6 11z"></path><circle cx="12" cy="10" r="2.2"></circle></svg>';
function mapButton(key, label){
  if(!key) return "";
  const name = label === undefined ? tt("map.btn.show.this", "Show this building on map")
    : tt("map.btn.show", "Show {name} on map", {name: String(label)});
  return `<button type="button" class="map-shortcut" data-map-key="${attr(key)}" aria-label="${attr(name)}" title="${attr(tt("map.btn.title", "Show on map"))}">${MAP_ICON}</button>`;
}
function mapRef(b, label){
  return b ? `${ssEsc(label === undefined ? shortName(b) : label)}${mapButton(b.key, b.name || b.address)}` : "—";
}
function siteLink(b, label){
  if(!b) return "—";
  const text = ssEsc(label === undefined ? shortName(b) : label);
  const href = typeof siteHref === "function" ? siteHref(b.key) : "";
  return href ? `<a class="ss-sl" href="${attr(href)}" data-tip="${attr(tt("map.site.open", "Open its page"))}">${text}</a>` : text;
}
const SS_PAGE = '<span class="ss-i"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="3" width="16" height="18" rx="2"></rect><path d="M8 8h8M8 12h8M8 16h5"></path></svg></span>';
let cityMapAssets = null, cityMapPage = null, cityMapOverlay = null, cityMapCharacter;
const mapViews = new Set();
async function loadCityMap(){
  if(!cityMapAssets){
    cityMapAssets = (async () => {
      const embedded = window.BIG_COPILOT_MAP;
      const response = embedded ? null : await fetch(`maps/locations.json?v=${window.LEDGER_BUILD || "1"}`);
      if(response && !response.ok) throw new Error(tt("map.err.data", "Map data could not be loaded."));
      const data = embedded?.data || await response.json();
      if(data.schema !== 1 || !Array.isArray(data.buildings)) throw new Error(tt("map.err.schema", "Unsupported map data."));
      let imageUrl = embedded?.image;
      if(!imageUrl){
        const image = await fetch(`maps/${data.image}?v=${data.imageHash}`);
        if(!image.ok) throw new Error(tt("map.err.bg", "Map background could not be loaded."));
        imageUrl = URL.createObjectURL(await image.blob());
      }
      const image = new Image(); image.src = imageUrl;
      try { await image.decode(); } catch(error){
        if(!embedded) URL.revokeObjectURL(imageUrl);
        throw new Error(tt("map.err.bgshow", "Map background could not be displayed."), {cause: error});
      }
      let previewUrl = imageUrl;
      try {
        const canvas = document.createElement('canvas');
        canvas.width = 3600; canvas.height = Math.round(3600*data.viewBox[3]/data.viewBox[2]);
        canvas.getContext('2d').drawImage(image,0,0,canvas.width,canvas.height);
        const blob = await new Promise(resolve=>canvas.toBlob(resolve));
        if(blob){
          const url=URL.createObjectURL(blob), preview=new Image(); preview.src=url;
          try {await preview.decode(); previewUrl=url;} catch(error){URL.revokeObjectURL(url);}
        }
        canvas.width=canvas.height=0;
      } catch(error){ /* Vector rendering remains available if caching fails. */ }
      const buildings = data.buildings.map(b => b.hood ? {...b, hood: hoodKeyOf(b.hood) || b.hood} : b);
      return {...data, buildings, imageUrl, previewUrl, byKey:new Map(buildings.map(b => [b.key,b]))};
    })().catch(error => { cityMapAssets = null; throw error; });
  }
  return cityMapAssets;
}
function mapBusinesses(){ return new Map((D?.businesses || []).map(b => [b.key,b])); }
function mapFindings(){
  const result = new Map();
  if(!D) return result;
  for(const a of [...alertLines(), ...(alertMinor().rows || [])]){
    if(!a.siteKey || kindOff(a)) continue;
    if(!result.has(a.siteKey)) result.set(a.siteKey, []);
    result.get(a.siteKey).push(a);
  }
  return result;
}
function mapKind(findings){
  if(!findings || !findings.length) return "";
  if(findings.some(a => a.level === "critical")) return "crit";
  if(findings.some(a => a.level === "warn")) return "watch";
  return "info";
}
function mapAddress(label, key){ return `${ssEsc(label)}${mapButton(key,label)}`; }
const hoodCode = (b, hood) => b?.code || (typeof HOOD_TAGS === "object" && HOOD_TAGS[hood])
  || hoodName(hood).split(/\s+/).map(w => w[0]).join("").slice(0, 2).toUpperCase();
const PICK_ZOOM = 2.6;
const CARD_GAP = 16;
const GLIDE_MS = 700;

const FINDER_CATS = ["retail", "office", "warehouse", "cinema", "theater"];
function mapKindName(t){
  switch(t){
    case "retail": return tt("map.kind.retail", "Retail");
    case "office": return tt("map.kind.office", "Office");
    case "warehouse": return tt("map.kind.warehouse", "Warehouse");
    case "cinema": return tt("map.kind.cinema", "Cinema");
    case "theater": return tt("map.kind.theater", "Theater");
    case "residential": return tt("map.kind.residential", "Residential");
    case "special": return tt("map.kind.special", "Special");
    default: return `${String(t || "").charAt(0).toUpperCase()}${String(t || "").slice(1)}`;
  }
}
function mapKindWord(t){
  switch(t){
    case "retail": return tt("map.kindw.retail", "retail");
    case "office": return tt("map.kindw.office", "office");
    case "warehouse": return tt("map.kindw.warehouse", "warehouse");
    case "cinema": return tt("map.kindw.cinema", "cinema");
    case "theater": return tt("map.kindw.theater", "theater");
    default: return String(t);
  }
}
const FINDER_KEY = "ba_finder_v1";
const premises = () => eePremises(D?.premises || null);
const mapCompare = (a, b) => typeof gnCompare === 'function' ? gnCompare(a, b) : String(a).localeCompare(String(b));
const mapCharacter = () => D?.meta?.character || D?.supply?.factories?.character || D?.meta?.save || "";
const capText = c => c == null ? "—" : String(c);
const finderFits = (v, lo, hi) => !(lo && (v == null || v < lo)) && !(hi && (v == null || v > hi));
const hoodTag = hood => hoodCode(null, hood);
const FINDER_SHOWS = ["rent", "takeover", "sale"];
function finderShowName(k){
  switch(k){
    case "rent": return tt("map.show.available", "Available");
    case "takeover": return tt("map.show.takeover", "To take over");
    case "sale": return tt("map.show.sale", "For sale");
    default: return undefined;
  }
}
function finderShowTip(k){
  switch(k){
    case "rent": return tt("map.show.available.tip", "Buildings available for rent and empty buildings you already rent.");
    case "takeover": return tt("map.show.takeover.tip2", "Rival businesses you can make an offer to in-game, with estimated takeover prices where known.") + " " + tt("map.show.takeover.tip3", "Game services like banks and wholesalers are not for sale.");
    default: {
      const intro = tt("map.show.sale.tip2", "Whole buildings for sale, with the rent they earn at the best price once full.");
      const days = (premises()?.forSale || []).map(s => s.payback).filter(n => n != null).sort((a, b) => a - b);
      if(!days.length) return intro;
      const mid = Math.floor(days.length / 2), median = days.length % 2 ? days[mid] : (days[mid - 1] + days[mid]) / 2;
      return intro + " " + tt("map.show.sale.tip.payback3", "Payback is about {n:,} days for nearly every one of them.", {n: Math.round(median / 50) * 50});
    }
  }
}
const finderDefaults = () => ({on:false, cat:"retail", type:"", show:"rent",
  hoods:null, layouts:[], minM2:0, maxM2:0, minCap:0, maxCap:0, minTraffic:0, sort:"score", sortPicked:false, saleSort:"price"});
const askingPrice = n => n == null ? "—"
  : n >= 1e9 ? tt("map.price.bn", "${x}bn", {x: (n / 1e9).toFixed(n >= 1e10 ? 1 : 2)}) : money(n);
const takeoverLabel = () => tt("map.col.takeoverPrice", "Est. takeover price");
const buildingPriceLabel = () => tt("map.col.buildingPrice", "Building price");
const buildingPriceNote = listed => listed
  ? tt("map.buildingPrice.listed", "The asking price for the whole building, separate from buying the business.")
  : tt("map.buildingPrice.unlisted", "This building is not listed for sale in this save.");
const finderTakeoverPrice = b => b?.status === 'rival' ? b.takeoverPrice : null;
const takeoverNote = b => b?.type === 'warehouse'
  ? tt("map.takeover.unsupported", "The game does not provide a takeover valuation for this building type.")
  : b && b.takeoverPrice == null
  ? tt("map.takeover.unknown", "No takeover estimate is available for this business's income history and furnished layout.")
  : tt("map.takeover.estimate", "BizMan's estimated business valuation: three years of average income plus the furnished layout value.") + " " + tt("map.takeover.estimate.offer", "The rival may accept a different offer; this does not buy the building.");
const finderTakeoverCell = b => {
  const note = !b ? tt("map.takeover.noData", "No takeover estimate is available for this address.")
    : b.status !== 'rival' ? tt("map.takeover.noRival", "There is no rival business to take over at this address.") : takeoverNote(b);
  return `<span class="v fr-takeover-price" data-tip="${attr(note)}">${ssEsc(askingPrice(finderTakeoverPrice(b)))}</span>`;
};
const finderBuildingCell = listing => `<span class="v fr-building-price" data-tip="${attr(buildingPriceNote(!!listing))}">${ssEsc(askingPrice(listing?.price))}</span>`;
const mapUnnamed = () => tt("map.unnamed", "unnamed");
const mapBusiness = () => tt("map.business", "business");
const finderStatus = b => OpenStoreModel.emptyLease(b) ? tt("map.status.rentedEmpty", "Already rented · empty")
  : b.status === "vacant" ? tt("map.status.vacant", "Vacant · for rent")
  : b.status === "rival" ? tt("map.status.rival", "Rival: {name} · {type}", {name: b.occupant?.name || mapUnnamed(), type: b.occupant?.type || mapBusiness()})
  : b.status === "service" ? tt("map.status.service", "Game service · {name} · {type}", {name: b.occupant?.name || mapUnnamed(), type: b.occupant?.type || mapBusiness()})
  : b.status === "mine" ? tt("map.status.mine", "Yours")
  : b.type === "residential" ? tt("map.status.residential", "Residential") : tt("map.status.na", "Not for rent");
const rivalName = n => n == null ? null : (premises()?.rivalNames || {})[n] || null;
const rivalTag = (n, lead) => {
  const start = lead === "start";
  if(n == null) return start ? tt("map.rival.co", "Rival company") : tt("map.rival.co.inline", "rival company");
  const name = rivalName(n);
  return name ? ssEsc(name) : `<span data-tip="${attr(tt("map.rival.tip", "The save names a rival company once it has opened a business; until then only its number is stable."))}">${
    start ? tt("map.rival.co.n", "Rival company {n}", {n}) : tt("map.rival.co.inline.n", "rival company {n}", {n})}</span>`;
};
const typeLabel = t => mapKindName(t);
function rentNote(){
  const rent = premises()?.rent, check = rent?.check, deposit = rent?.deposit?.check;
  if(rent?.economyExpansion){
    const measured=check?.leases ? tt('map.ee.check', {one:'EE estimated rent matches {n} current lease within {p:.1f}%.',other:'EE estimated rent matches {n} current leases within {p:.1f}%.'}, {n:check.leases,p:check.worst*100})
      : tt('map.ee.nocheck', 'No eligible current lease to check EE estimated rent against.');
    const paid=deposit?.deposits ? tt('map.ee.depositCheck', {one:'EE deposit estimates match {n} payment within {p:.1f}%.',other:'EE deposit estimates match {n} payments within {p:.1f}%.'}, {n:deposit.deposits,p:deposit.worst*100}) : '';
    return `${eeSourceText(rent.economyExpansion)} ${measured} ${paid}`.trim();
  }
  const tail = deposit && deposit.deposits
    ? " " + tt("map.rent.deposits", "Deposits matched your {n} within {p:.1f}%.", {n: deposit.deposits, p: deposit.worst * 100}) : "";
  if(!check || !check.leases) return tt("map.rent.nocheck", "Est. rent is fitted to observed leases; the save stores no rent for a vacant building, and you have no current lease to check against.") + tail;
  return tt("map.rent.check", {
    one: "Est. rent is fitted to observed leases; the save stores no rent for a vacant building. It matches your {n} current lease within {p:.1f}%.",
    other: "Est. rent is fitted to observed leases; the save stores no rent for a vacant building. It matches your {n} current leases within {p:.1f}%."},
    {n: check.leases, p: check.worst * 100}) + tail;
}
function depositNote(b){
  if(b.ee?.owned) return tt('map.ee.owned', 'Owned building: no Economy Expansion rent, deposit or running costs.');
  if(b.status === "mine") return tt("map.deposit.paid", "Already rented: no additional rental deposit.");
  if(b.deposit == null) return tt("map.deposit.none", "No deposit estimate for this building.");
  const ee=premises()?.rent?.economyExpansion;
  if(ee?.rent.rebalance) return tt('map.ee.deposit', 'Economy Expansion deposit: {n} days of estimated rent at {r:$}/day.', {n:ee.depositDays,r:b.rent});
  const factors = premises()?.rent?.deposit?.factors || {};
  const days = b.type === "warehouse" ? factors.warehouse : factors.lease;
  const n = days ? Math.round(days) : 0;
  if(days && b.rent != null) return tt("map.deposit.days.rent", {
    one: "Estimated deposit, about {n} day of rent; est. rent {r:$}/day.",
    other: "Estimated deposit, about {n} days of rent; est. rent {r:$}/day."}, {n, r: b.rent});
  if(days) return tt("map.deposit.days", {one: "Estimated deposit, about {n} day of rent.",
    other: "Estimated deposit, about {n} days of rent."}, {n});
  if(b.rent != null) return tt("map.deposit.rent", "Estimated deposit; est. rent {r:$}/day.", {r: b.rent});
  return tt("map.deposit.plain", "Estimated deposit.");
}
const SHADE_LEAD = 46, SHADE_SIDE = 18;
const shadeScore = (t, top) =>
  `color-mix(in oklab, var(--accent) ${Math.round(4 + Math.max(0, Math.min(1, t)) * (top - 4))}%, var(--surface))`;
const finderWhy = () => tt("map.finder.why", "Score = foot traffic × the neighbourhood's demand for the type ÷ 100. Both numbers are the game's own. Rent, rivals, size and capacity are shown but do not change the score; click a column to sort by it instead. Any type takes the neighbourhood's strongest type of the category.");
const FINDER_SAVED_KEY = "ba_finder_saved_v1";
const FINDER_SAVED_MAX = 8;
const finderSaleSort = key => ['payback', 'takeoverPrice'].includes(key) ? key : 'price';
const finderPick = fs => Object.fromEntries(Object.keys(finderDefaults()).filter(k => k !== "on").map(k => [k, k === "saleSort" ? finderSaleSort(fs[k]) : fs[k]]));
let finderSavedList = null;
const finderHoodKeys = hoods => hoods.map(hoodKeyOf).filter(Boolean);
const finderOldHoods = hoods => Array.isArray(hoods) && hoods.some(h => hoodKeyOf(h) !== h);
const FINDER_KEPT = {
  hoods: v => Array.isArray(v) ? finderHoodKeys(v) : null,
  layouts: v => Array.isArray(v) ? v.filter(c => typeof c === "string") : [],
  show: (v, saved) => v || (saved.buy ? "takeover" : "rent"),
  vac: () => undefined, buy: () => undefined, sale: () => undefined, dir: () => undefined,
  saleSort: finderSaleSort,
  on: () => false,
};
function finderReadSaved(raw){
  let list = null;
  try{ list = JSON.parse(raw); }catch(e){}
  return (Array.isArray(list) ? list : [])
    .filter(s => s && typeof s.name === "string" && s.name.trim() && s.filters && typeof s.filters === "object")
    .slice(0, FINDER_SAVED_MAX)
    .map(s => Array.isArray(s.filters.hoods) ? {...s, filters: {...s.filters, hoods: finderHoodKeys(s.filters.hoods)}} : s);
}
function finderSaved(){
  if(!finderSavedList){
    const raw = remembered(FINDER_SAVED_KEY);
    let old = false;
    try{ old = (JSON.parse(raw) || []).some(s => finderOldHoods(s?.filters?.hoods)); }catch(e){}
    finderSavedList = finderReadSaved(raw);
    if(old) finderKeepSaved(finderSavedList);
  }
  return finderSavedList;
}
function finderKeepSaved(list){
  finderSavedList = list;
  rememberJson(FINDER_SAVED_KEY, list);
}
window.addEventListener("storage", e => {
  if(e.key !== FINDER_SAVED_KEY) return;
  finderSavedList = finderReadSaved(e.newValue);
  cityMapPage?.update();
});
function finderSortName(s){
  switch(s){
    case "score": return tt("map.sortname.score", "score");
    case "traffic": return tt("map.sortname.traffic", "traffic");
    case "demand": return tt("map.sortname.demand", "demand");
    case "m2": return tt("map.sortname.m2", "m²");
    case "cap": return tt("map.sortname.cap", "cap");
    case "deposit": return tt("map.sortname.deposit", "upfront");
    case "takeoverPrice": return tt("map.sortname.takeoverPrice", "estimated takeover price");
    case "buildingPrice": return tt("map.sortname.buildingPrice", "building price");
    case "rent": return tt("map.sortname.rent", "rent");
    default: return s;
  }
}
function finderRange(what, lo, hi){
  if(!lo && !hi) return "";
  if(what === "m2") return lo && hi ? tt("map.range.m2", "m² {lo}–{hi}", {lo, hi})
    : lo ? tt("map.range.m2.min", "m² ≥ {lo}", {lo}) : tt("map.range.m2.max", "m² ≤ {hi}", {hi});
  return lo && hi ? tt("map.range.cap", "capacity {lo}–{hi}", {lo, hi})
    : lo ? tt("map.range.cap.min", "capacity ≥ {lo}", {lo}) : tt("map.range.cap.max", "capacity ≤ {hi}", {hi});
}

let floorPlanAssets = null;
function loadFloorPlans(){
  if(!floorPlanAssets) floorPlanAssets = (async () => {
    const embedded = window.BIG_COPILOT_MAP;
    const data = embedded ? embedded.plans
      : await fetch(`maps/floor-plans.json?v=${window.LEDGER_BUILD || "1"}`).then(r => r.ok ? r.json() : null);
    return data?.schema === 1 && data.plans && data.kinds ? data : null;
  })().catch(() => null);
  return floorPlanAssets;
}
const FLOOR_PLAN_PX = 24;
const floorPlanTip = () => tt("map.plan.tip", "The game's own layout for the building, seen from above and shown the way the game stores it, so the top is not necessarily north or the street. Walls are grey, windows blue and doors green; a door on the outside wall is an entrance. In a warehouse, the gaps in the floor are the loading bays. m² and cap are the game's figures for the size.");
function floorPlanSvg(plan, s, label){
  const k = s / FLOOR_PLAN_PX;
  return `<svg class="lp-svg" viewBox="0 0 ${plan.w} ${plan.h}" width="${(plan.w * k).toFixed(1)}" height="${(plan.h * k).toFixed(1)}" shape-rendering="crispEdges" role="img" aria-label="${attr(label)}">${
    ["f", "b", "w", "n", "d"].filter(c => plan.paths[c]).map(c => `<path class="lp-${c}" d="${plan.paths[c]}"></path>`).join('')}</svg>`;
}
function floorPlanScale(s){
  const m = [1, 2, 5, 10, 20, 50].find(n => n * s >= 36) || 50;
  return `<span class="lp-scale" aria-label="${attr(tt("map.plan.scale", {one: "Scale: {n} metre", other: "Scale: {n} metres"}, {n: m}))}"><i style="width:${(m * s).toFixed(1)}px"></i><span>${
    ssEsc(tt("map.plan.metres", "{n} m", {n: m}))}</span></span>`;
}

const MAP_WORDS = {
  get loading(){ return tt("map.loading", "Loading map…"); },
  get retry(){ return tt("map.retry", "Retry map"); },
  get layers(){ return tt("map.layers", "Layers"); },
  get mine(){ return tt("map.layer.mine", "Mine"); },
  get mineTip(){ return tt("map.layer.mine.tip", "Your businesses. Click to hide them."); },
  get own(){ return tt("map.layer.own", "Owned"); },
  get ownTip(){ return tt("map.layer.own.tip", "Buildings you own, dashed blue on the map."); },
  get home(){ return tt("map.layer.home", "Homes"); },
  get homeTip(){ return tt("map.layer.home.tip", "Homes you rent, white on the map."); },
  get fnd(){ return tt("map.layer.fnd", "Findings"); },
  get fndTip(){ return tt("map.layer.fnd.tip", "Sites with a finding in Needs attention. Red is critical, amber is worth a look, grey is for information. The dots show once you zoom in."); },
  get all(){ return tt("map.layer.all", "All"); },
  get allTip(){ return tt("map.layer.all.tip", "Every address in the city, as faint outlines. Off by default."); },
  get layersWhy(){ return tt("map.layers.why", "The chips are layers: your businesses, buildings you own, homes you rent, sites with a finding, every address. Click one to switch it off; off is dimmed, never gone. Pick a place from the list or on the map and its card opens beside the building. Drag to pan, wheel to zoom."); },
  get findPlace(){ return tt("map.search.aria", "Find a place"); },
  get search(){ return tt("map.search.ph", "Search"); },
  get canvas(){ return tt("map.canvas.aria", "City map. Select a building or use the places list."); },
  get close(){ return tt("map.card.close", "Close"); },
  get itsPage(){ return tt("map.card.page", "its page"); },
  get zoom(){ return tt("map.zoom.aria", "Map zoom"); },
  get zoomIn(){ return tt("map.zoom.in", "Zoom in"); },
  get zoomOut(){ return tt("map.zoom.out", "Zoom out"); },
  get city(){ return tt("map.zoom.city", "Whole city"); },
  get full(){ return tt("map.zoom.full", "Full screen"); },
  get found(){ return tt("map.places.aria", "Premises found"); },
  get finder(){ return tt("map.finder.name", "Find a location"); },
  get isNew(){ return tt("map.new", "New"); },
  get rowKind(){ return tt("map.row.kind", "Kind"); },
  get rowType(){ return tt("map.row.type", "Type"); },
  get rowShow(){ return tt("map.row.show", "Show"); },
  get rowWhere(){ return tt("map.row.where", "Where"); },
  get rowSize(){ return tt("map.row.size", "Size"); },
  get rowCap(){ return tt("map.row.cap", "Capacity"); },
  get rowTraffic(){ return tt("map.row.traffic", "Traffic"); },
  get rowLayout(){ return tt("map.row.layout", "Layout"); },
  get rowSaved(){ return tt("map.row.saved", "Saved"); },
  get typeAria(){ return tt("map.type.aria", "Business type"); },
  get anyType(){ return tt("map.type.any", "Any type"); },
  get min(){ return tt("map.num.min", "min"); },
  get max(){ return tt("map.num.max", "max"); },
  get m2(){ return tt("map.unit.m2", "m²"); },
  get minM2(){ return tt("map.num.minm2", "Smallest floor area in square metres"); },
  get maxM2(){ return tt("map.num.maxm2", "Largest floor area in square metres"); },
  get minCap(){ return tt("map.num.mincap", "Smallest building capacity"); },
  get maxCap(){ return tt("map.num.maxcap", "Largest building capacity"); },
  get minTraffic(){ return tt("map.num.mintraffic", "Least foot traffic"); },
  get layouts(){ return tt("map.layouts.aria", "Layouts"); },
  get anyLayout(){ return tt("map.layouts.any", "Any layout"); },
  get saved(){ return tt("map.saved.aria", "Saved searches"); },
  get nameAria(){ return tt("map.saved.name", "Name for this search"); },
  get save(){ return tt("map.saved.save", "Save"); },
  get saveTip(){ return tt("map.saved.save.tip", "Save these filters and the sort under a name. Every character shares the saved searches; a name already taken is replaced."); },
  get cancel(){ return tt("map.saved.cancel", "Cancel saving"); },
  get catRetail(){ return mapKindName("retail"); },
  get catOffice(){ return mapKindName("office"); },
  get catWarehouse(){ return mapKindName("warehouse"); },
  get catCinema(){ return mapKindName("cinema"); },
  get catTheater(){ return mapKindName("theater"); },
  get showRent(){ return finderShowName("rent"); },
  get showRentTip(){ return finderShowTip("rent"); },
  get showTakeover(){ return finderShowName("takeover"); },
  get showTakeoverTip(){ return finderShowTip("takeover"); },
  get showSale(){ return finderShowName("sale"); },
  get showSaleTip(){ return finderShowTip("sale"); },
  get fromPlan(){ return tt("map.fplan.from", "from the plan"); },
};
const mapWordKey = (lead, k) => lead + k.charAt(0).toUpperCase() + k.slice(1);
const MAP_WORD_ATTRS = [["data-mw-tip", "data-tip"], ["data-mw-aria", "aria-label"], ["data-mw-ph", "placeholder"]];
function mapRelabel(root){
  root.querySelectorAll('[data-mw]').forEach(el => {
    const word = MAP_WORDS[el.dataset.mw];
    if(word === undefined) return;
    const text = [...el.childNodes].find(n => n.nodeType === 3 && n.textContent.trim());
    if(text) text.textContent = word; else if(!el.children.length) el.textContent = word;
  });
  MAP_WORD_ATTRS.forEach(([a, target]) => root.querySelectorAll(`[${a}]`).forEach(el => {
    const word = MAP_WORDS[el.getAttribute(a)];
    if(word !== undefined) el.setAttribute(target, word);
  }));
}
if(typeof ttOnChange === "function") ttOnChange(() => mapViews.forEach(view => { mapRelabel(view.root); view.paintLayouts(); }));

let mapLayoutUi = null, mapLayoutView = null, mapLayoutAnchor = null;
function mapLayoutPlace(){
  if(!mapLayoutAnchor?.isConnected || !mapLayoutAnchor.getClientRects().length){ mapLayoutUi?.close(false); return; }
  popFit(mapLayoutUi.el, mapLayoutAnchor.getBoundingClientRect(), 6);
}
function mapLayoutPaint(){
  if(!mapLayoutUi?.isOpen()) return;
  const view = mapLayoutView, pop = mapLayoutUi.el;
  if(!premises() || !view?.finderOn()){ mapLayoutUi.close(false); return; }
  const keys = view.layoutKeys(), sig = JSON.stringify([keys, ttLang]);
  const search = pop.querySelector('input'), list = pop.querySelector('.flayout-options');
  pop.setAttribute('aria-label', MAP_WORDS.layouts);
  search.placeholder = tt("map.layouts.search", "Search layouts…");
  search.setAttribute('aria-label', tt("map.layouts.search", "Search layouts…"));
  const clear = pop.querySelector('[data-layout-clear]');
  clear.textContent = MAP_WORDS.anyLayout;
  clear.setAttribute('aria-pressed', String(!view.fs.layouts.length));
  list.setAttribute('aria-label', MAP_WORDS.layouts);
  if(list.dataset.sig !== sig){
    const focused = document.activeElement?.dataset.flay;
    list.dataset.sig = sig;
    list.innerHTML = keys.map(code => `<button type="button" class="flayout-option" data-flay="${attr(code)}" aria-pressed="false"><span translate="no">${ssEsc(code)}</span><span class="flayout-tick" aria-hidden="true">✓</span></button>`).join('');
    if(focused) (Array.from(list.children).find(el => el.dataset.flay === focused) || search).focus({preventScroll:true});
  }
  const term = search.value.trim().toLowerCase();
  list.querySelectorAll('[data-flay]').forEach(el => {
    el.hidden = !el.dataset.flay.toLowerCase().includes(term);
    el.setAttribute('aria-pressed', String(view.fs.layouts.includes(el.dataset.flay)));
  });
  const empty = pop.querySelector('.flayout-empty');
  empty.textContent = tt("map.layouts.empty", "No matching layouts.");
  empty.hidden = !!list.querySelector('[data-flay]:not([hidden])');
  mapLayoutUi.place();
}
function mapLayoutOpen(view, anchor){
  if(!premises()) return;
  if(mapLayoutUi?.isOpen() && mapLayoutAnchor === anchor){ mapLayoutUi.close(true); return; }
  mapLayoutUi?.close(false);
  mapLayoutView = view; mapLayoutAnchor = anchor;
  if(!mapLayoutUi){
    mapLayoutUi = bodyPopover({id:'mapLayoutPop', className:'flayout-pop', anchor:() => mapLayoutAnchor,
      place:mapLayoutPlace, escPrevent:true, onClose:() => {
        if(mapLayoutUi.el.hasAttribute('popover') && mapLayoutUi.el.matches(':popover-open')) mapLayoutUi.el.hidePopover();
      }});
    const pop = mapLayoutUi.el;
    if(typeof pop.showPopover === 'function' && typeof pop.hidePopover === 'function') pop.setAttribute('popover', 'manual');
    pop.dataset.odNeeds = 'premises';
    pop.innerHTML = `<input type="search" autocomplete="off" spellcheck="false"><button type="button" class="flayout-any" data-layout-clear aria-pressed="true"></button><div class="flayout-options" role="group"></div><p class="flayout-empty" role="status" hidden></p>`;
    pop.addEventListener('input', mapLayoutPaint);
    pop.addEventListener('click', e => {
      const pick = e.target.closest('[data-flay], [data-layout-clear]');
      if(!pick || !premises()) return;
      const fs = mapLayoutView.fs, code = pick.dataset.flay;
      fs.layouts = !code ? [] : fs.layouts.includes(code) ? fs.layouts.filter(c => c !== code) : [...fs.layouts, code];
      mapLayoutView.showAll = false; mapLayoutView.saveFinder(); mapLayoutView.update();
    });
    pop.addEventListener('keydown', e => {
      if(e.key === 'Tab'){
        const stops = [...pop.querySelectorAll('input, button')].filter(el => !el.disabled && el.getClientRects().length);
        if(e.shiftKey && document.activeElement === stops[0]){ e.preventDefault(); mapLayoutUi.close(true); }
        else if(!e.shiftKey && document.activeElement === stops.at(-1)) mapLayoutUi.close(true);
        return;
      }
      if(e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
      const choices = [...pop.querySelectorAll('[data-flay]:not([hidden])')];
      if(!choices.length) return;
      e.preventDefault();
      const i = choices.indexOf(document.activeElement), next = i < 0 ? (e.key === 'ArrowDown' ? 0 : choices.length - 1) : i + (e.key === 'ArrowDown' ? 1 : -1);
      (choices[(next + choices.length) % choices.length] || choices[0]).focus();
    });
    document.addEventListener('focusin', e => {
      if(mapLayoutUi.isOpen() && !pop.contains(e.target) && e.target !== mapLayoutAnchor) mapLayoutUi.close(false);
    });
  }
  anchor.setAttribute('aria-controls', 'mapLayoutPop');
  const host = document.fullscreenElement?.contains(anchor) ? document.fullscreenElement : document.body;
  if(mapLayoutUi.el.parentElement !== host) host.appendChild(mapLayoutUi.el);
  mapLayoutUi.el.querySelector('input').value = '';
  mapLayoutUi.open();
  if(mapLayoutUi.el.hasAttribute('popover')) mapLayoutUi.el.showPopover();
  mapLayoutPaint();
  mapLayoutUi.el.scrollTop = 0;
  hideTip();
  mapLayoutUi.el.querySelector('input').focus({preventScroll:true});
}

class CityMapView {
  constructor(root, options = {}){
    this.root = root; this.selected = null; this.box = null; this.hot = null;
    this.planning = options.plan || null;
    this.panel = options.panel !== false || !!this.planning;
    this.layers = {mine:true, own:true, home:true, fnd:true, all:false}; this.query = "";
    this.fs = this.planning ? this.planState(this.planning.preset) : finderDefaults();
    this.root.classList.add("city-map");
    this.root.classList.toggle("fplan", !!this.planning);
    this.buildToken = 0;
    this.mq = window.matchMedia ? window.matchMedia('(max-width:760px)') : null;
    this.narrow = !!this.mq?.matches;
    this.mq?.addEventListener?.('change', () => { this.narrow = this.mq.matches; this.citymap?.classList.toggle('narrow', this.narrow); this.rect = null;
      if(!this.svg) return; if(this.selected) this.select(this.selected, true); else this.reset(); });
    this.root.addEventListener('click', e => {
      if(!this.svg) return;
      const pick = e.target.closest('[data-pick]');
      if(pick){
        this.select(pick.dataset.pick);
        if(this.narrow && this.list?.contains(pick) && this.stage){
          const r = this.stage.getBoundingClientRect(), mast = document.querySelector('.wrap .mast');
          const top = mast && getComputedStyle(mast).position === 'sticky' ? mast.getBoundingClientRect().bottom : 0;
          if(r.top < top || r.top > innerHeight) window.scrollBy({top: r.top - top, behavior: REDUCED ? 'auto' : 'smooth'});
        }
        return;
      }
      const sorter = e.target.closest('.fhead [data-s]');
      if(sorter){ this.sortBy(sorter.dataset.s); return; }
      if(e.target.closest('[data-more]')){ this.showAll = true; this.update(); return; }
      const action = e.target.closest('[data-action]')?.dataset.action;
      if(action === 'in' || action === 'out') this.zoom(action === 'in' ? .65 : 1.5);
      if(action === 'reset') this.reset(true);
      if(action === 'full') this.toggleFullscreen();
      if(action === 'close') this.deselect();
      if(action === 'plan' && this.planning && this.selected) this.planning.onPlan?.(this.selected);
      if(action === 'details' && !inSiteLink(e)){
        e.preventDefault();
        if($('locationMapDialog').open) $('locationMapDialog').close();
        siteOpenOver(this.selected);
      }
    });
    this.root.addEventListener('keydown', e => {
      if(e.key !== 'Enter' && e.key !== ' ') return;
      const sorter = e.target.closest?.('.fhead [data-s]');
      if(!sorter) return;
      e.preventDefault();
      this.sortBy(sorter.dataset.s);
    });
    root.innerHTML = `<p class="map-status" role="status" data-mw="loading">${ssEsc(MAP_WORDS.loading)}</p>`;
    mapViews.add(this);
    this.ready = this.load();
  }
  async load(){
    try {
      this.assets = await loadCityMap();
      this.build(); this.update();
      return true;
    } catch(error){
      this.root.innerHTML = `<p class="map-status" role="status">${ssEsc(error.message)}</p><button type="button" class="btn2" data-mw="retry">${ssEsc(MAP_WORDS.retry)}</button>`;
      this.root.querySelector('button').onclick = () => {
        this.ready = this.load();
        this.ready.then(ok=>{if(ok && this.selected)this.select(this.selected,true,this.freshSelection);});
      };
      return false;
    }
  }
  build(){
    const a = this.assets, id = this.root.id;
    const clipId = `${id}-clip`;
    const head = this.panel && !this.planning ? `<div class="sechead map-head moff">
      <span class="layers" role="group" aria-label="${attr(MAP_WORDS.layers)}" data-mw-aria="layers">
        <button type="button" class="sev lay mine" data-l="mine" aria-pressed="true" data-tip="${attr(MAP_WORDS.mineTip)}" data-mw-tip="mineTip"><i></i><span class="lw" data-mw="mine">${ssEsc(MAP_WORDS.mine)}</span><span class="n">0</span></button>
        <button type="button" class="sev lay own" data-l="own" aria-pressed="true" data-tip="${attr(MAP_WORDS.ownTip)}" data-mw-tip="ownTip"><i></i><span class="lw" data-mw="own">${ssEsc(MAP_WORDS.own)}</span><span class="n">0</span></button>
        <button type="button" class="sev lay home" data-l="home" aria-pressed="true" data-tip="${attr(MAP_WORDS.homeTip)}" data-mw-tip="homeTip"><i></i><span class="lw" data-mw="home">${ssEsc(MAP_WORDS.home)}</span><span class="n">0</span></button>
        <button type="button" class="sev lay fnd" data-l="fnd" aria-pressed="true" data-tip="${attr(MAP_WORDS.fndTip)}" data-mw-tip="fndTip"><i></i><span class="lw" data-mw="fnd">${ssEsc(MAP_WORDS.fnd)}</span><span class="n">0</span></button>
        <button type="button" class="sev lay all off" data-l="all" aria-pressed="false" data-tip="${attr(MAP_WORDS.allTip)}" data-mw-tip="allTip"><i></i><span class="lw" data-mw="all">${ssEsc(MAP_WORDS.all)}</span><span class="n">${a.buildings.length}</span></button>
      </span>
      <span class="why" data-tip="${attr(MAP_WORDS.layersWhy)}" data-mw-tip="layersWhy"><i>?</i></span>
      <span class="aside"><label class="srch">${ICON.search}<input id="${id}-search" type="search" aria-label="${attr(MAP_WORDS.findPlace)}" data-mw-aria="findPlace" data-control="search" placeholder="${attr(MAP_WORDS.search)}" data-mw-ph="search" autocomplete="off"><span class="cnt mono" aria-live="polite"></span></label></span>
    </div>` : "";
    this.root.innerHTML = `${head}<div class="citymap${this.narrow ? " narrow" : ""}"><div class="stage" data-stage>
      <svg class="map-canvas" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="${attr(MAP_WORDS.canvas)}" data-mw-aria="canvas">
      <defs><clipPath id="${clipId}"><rect class="map-region-clip" x="0" y="0" width="${a.viewBox[2]}" height="${a.viewBox[3]}"/></clipPath></defs><g clip-path="url(#${clipId})"><image class="map-detail-background" x="0" y="0" width="${a.viewBox[2]}" height="${a.viewBox[3]}" href="${a.imageUrl}"/><image class="map-fast-background" x="0" y="0" width="${a.viewBox[2]}" height="${a.viewBox[3]}" href="${a.previewUrl}"/>
      <g class="map-footprints">${a.buildings.map(b => `<path class="location fp" data-location="${ssEsc(b.key)}" d="${b.path}" fill-rule="evenodd"><title>${ssEsc(b.address)}</title></path>`).join('')}</g>
      <g class="map-pips"></g></g></svg>
      <div class="layer">${(a.districtLabels || []).map(l=>`<span class="dlabel" data-x="${l.anchor[0]}" data-y="${l.anchor[1]}">${ssEsc(l.label)}</span>`).join('')}
        <div class="shadow" aria-hidden="true"></div><div class="ball" aria-hidden="true"><i></i><u></u></div>
        <div class="site" role="region" aria-live="polite" hidden><span class="tail"></span><button type="button" class="x" aria-label="${attr(MAP_WORDS.close)}" data-mw-aria="close">${ICON.x}</button><h3></h3><div class="sub"></div><div class="nums"></div><div class="st" hidden></div><div class="facts" hidden></div><div class="lp-plan" hidden></div><div class="fit" hidden></div><p class="why" hidden></p><div class="finds2"></div><button type="button" class="os-cta sm fplan-go" data-action="plan" hidden></button><a class="go2 ss-pagego" href="#detail" data-action="details" data-mw="itsPage">${SS_PAGE}${ssEsc(MAP_WORDS.itsPage)}</a></div>
      </div>
      ${this.panel ? this.finderControls() : ""}
      <div class="zoomer" role="group" aria-label="${attr(MAP_WORDS.zoom)}" data-mw-aria="zoom"><button type="button" class="ibtn" data-action="in" aria-label="${attr(MAP_WORDS.zoomIn)}" data-mw-aria="zoomIn">+</button><button type="button" class="ibtn" data-action="out" aria-label="${attr(MAP_WORDS.zoomOut)}" data-mw-aria="zoomOut">−</button><button type="button" class="ibtn" data-action="reset" aria-label="${attr(MAP_WORDS.city)}" data-mw-aria="city"${this.panel ? ` data-tip="${attr(MAP_WORDS.city)}" data-mw-tip="city"` : ''}>${ICON.home}</button>${this.panel && !this.planning && document.fullscreenEnabled ? `<button type="button" class="ibtn" data-action="full" aria-label="${attr(MAP_WORDS.full)}" data-mw-aria="full" data-tip="${attr(MAP_WORDS.full)}" data-mw-tip="full">${ICON.full}</button>` : ''}</div>
    </div>${this.panel ? `<aside class="places fonly" aria-label="${attr(MAP_WORDS.found)}" data-mw-aria="found">${this.finderPanel()}<div class="list"></div></aside>` : ""}</div>`;
    this.svg = this.root.querySelector('.map-canvas');
    this.stage = this.root.querySelector('[data-stage]');
    this.citymap = this.root.querySelector('.citymap');
    this.layer = this.root.querySelector('.layer');
    this.card = this.root.querySelector('.site');
    this.search = this.root.querySelector('[data-control="search"]');
    this.list = this.root.querySelector('.places .list');
    this.paths = new Map([...this.root.querySelectorAll('[data-location]')].map(p => [p.dataset.location,p]));
    this.pips = this.root.querySelector('.map-pips');
    this.districts = [...this.root.querySelectorAll('.dlabel')];
    if(this.search){
      this.search.oninput = () => { this.query = this.search.value; this.showAll = false; this.update(); };
      this.search.onkeydown = e => {
        if(e.key !== 'Enter' || !this.matches?.length) return;
        e.preventDefault(); this.select(this.matches[0].key);
      };
    }
    this.root.querySelectorAll('.lay').forEach(chip => chip.onclick = () => {
      const l = chip.dataset.l; this.layers[l] = !this.layers[l]; this.showAll = false;
      chip.classList.toggle('off', !this.layers[l]); chip.setAttribute('aria-pressed', String(this.layers[l]));
      this.update();
    });
    this.card.querySelector('.x').dataset.action = 'close';
    this.wireFinder();
    if(this.list){
      this.list.addEventListener('mouseover', e => { const p = e.target.closest('[data-pick]'); if(p) this.light(p.dataset.pick); });
      this.list.addEventListener('mouseout', e => { const p = e.target.closest('[data-pick]');
        if(p && !(e.relatedTarget && p.contains(e.relatedTarget))) this.light(null); });
    }
    this.buildToken++;
    this.wirePan();
    this.wireBall?.();
    this.resizeObserver?.disconnect();
    this.resizeObserver = new ResizeObserver(() => {
      this.rect=null; this.refit(); this.paintView();
      if(mapLayoutView === this) mapLayoutUi?.place();
    });
    this.citymap.addEventListener('fullscreenchange', () => {
      if(mapLayoutView === this && mapLayoutUi) mapLayoutUi.close(mapLayoutUi.el.contains(document.activeElement));
      this.rect = null; if(this.selected) this.select(this.selected, true); else this.reset();
    });
    this.resizeObserver.observe(this.svg);
    const panel = this.root.querySelector('.places');
    if(panel) this.resizeObserver.observe(panel);
    this.reset();
    if(typeof wireTips === "function") wireTips();
    if(typeof featureDiscovery === "object") featureDiscovery.refresh();
  }
  hoodList(){
    const P = premises(); if(!P) return [];
    return [...new Set(P.buildings.map(b => b.hood).filter(Boolean))]
      .sort((a, b) => mapCompare(hoodName(a), hoodName(b)));
  }
  hoodOn(hood){ return !this.fs.hoods || this.fs.hoods.includes(hood); }
  finderControls(){
    if((!premises() && !odOnDemand()) || this.planning) return "";
    return `<div class="fswitch"><button type="button" class="ibtn" data-f="tog" aria-pressed="false" data-visit-feature="floor-plans">${ICON.pin}<span data-mw="finder">${ssEsc(MAP_WORDS.finder)}</span><span class="feature-new" data-new-feature="floor-plans" aria-hidden="true" data-mw="isNew" hidden>${ssEsc(MAP_WORDS.isNew)}</span></button></div>`;
  }
  finderPanel(){
    const P = premises(); if(!P) return "";
    const row = (word, body, cls = "") => `<div class="frow${cls}"><span class="lab" data-mw="${word}">${ssEsc(MAP_WORDS[word])}</span>${body}</div>`;
    const kinds = FINDER_CATS.map(c =>
      `<button type="button" class="fchip cat" data-cat="${c}" aria-pressed="false" data-mw="${mapWordKey("cat", c)}">${ssEsc(mapKindName(c))}</button>`).join('');
    const hoods = this.hoodList().map(h =>
      `<button type="button" class="fchip hd"${hoodColorAttr(h)} data-h="${attr(h)}" aria-pressed="true" data-tip="${attr(hoodName(h))}">${ssEsc(hoodTag(h))}</button>`).join('');
    const numChip = (f, aria, unit = false) => `<label class="fchip num" data-mw="${f.startsWith("min") ? "min" : "max"}">${
      ssEsc(f.startsWith("min") ? MAP_WORDS.min : MAP_WORDS.max)}<input type="number" min="0" data-f="${f}" value="0" aria-label="${attr(MAP_WORDS[aria])}" data-mw-aria="${aria}">${
      unit ? `<b data-mw="m2">${ssEsc(MAP_WORDS.m2)}</b>` : ""}</label>`;
    const plan = this.planning;
    const typeRow = plan ? row('rowType', `<span class="fchip on fplan-type"></span><span class="fplan-note" data-mw="fromPlan">${ssEsc(MAP_WORDS.fromPlan)}</span>`, ' ftype')
      : row('rowType', `<label class="fsel"><select data-f="type" aria-label="${attr(MAP_WORDS.typeAria)}" data-mw-aria="typeAria"><option value="">${ssEsc(MAP_WORDS.anyType)}</option></select><i class="fchev">${ICON.chev}</i></label>`, ' ftype');
    return `<div class="filters fonly">
      ${plan ? "" : row('rowKind', kinds)}
      ${typeRow}
      ${row('rowShow', (plan ? ["rent"] : FINDER_SHOWS).map(key =>
        `<button type="button" class="fchip show" data-show="${key}" aria-pressed="false" data-tip="${attr(finderShowTip(key))}" data-mw-tip="${mapWordKey("show", key)}Tip" data-mw="${mapWordKey("show", key)}">${ssEsc(finderShowName(key))}<b>0</b></button>`).join('')
        + `<span class="why" tabindex="0" data-tip=""><i>?</i></span>`)}
      ${row('rowWhere', hoods)}
      ${row('rowSize', `${numChip("minM2", "minM2", true)}
        ${numChip("maxM2", "maxM2", true)}`)}
      ${row('rowCap', `${numChip("minCap", "minCap")}
        ${numChip("maxCap", "maxCap")}`)}
      ${row('rowTraffic', `${numChip("minTraffic", "minTraffic")}`)}
      ${row('rowLayout', `<button type="button" class="fchip flayout-toggle" data-f="layouts" aria-haspopup="dialog" aria-expanded="false"><span></span>${ICON.chev}</button>`, ' flayout')}
      ${plan ? "" : row('rowSaved', `<span class="fsaved" role="group" aria-label="${attr(MAP_WORDS.saved)}" data-mw-aria="saved"><span class="fsaved-list"></span><span class="fsaved-new">
        <label class="fchip fname" hidden><input type="text" maxlength="24" data-f="name" aria-label="${attr(MAP_WORDS.nameAria)}" data-mw-aria="nameAria"></label>
        <span class="fsave"><button type="button" class="fchip fnew" data-f="save" data-tip="${attr(MAP_WORDS.saveTip)}" data-mw-tip="saveTip" data-mw="save">${ICON.plus}${ssEsc(MAP_WORDS.save)}</button><button type="button" class="fdel" data-f="cancel" aria-label="${attr(MAP_WORDS.cancel)}" data-mw-aria="cancel" hidden>${ICON.x}</button></span>
      </span></span>`, ' fsaves')}
    </div>`;
  }
  wireFinder(){
    if(!this.panel) return;
    if(!this.filterGuard){
      this.filterGuard = true;
      ["click", "input", "change", "keydown"].forEach(type => this.root.addEventListener(type, e => {
        if(type === "keydown" && e.key !== "Enter" && e.key !== " ") return;
        if(premises() || e.target.closest('[data-od-retry]')) return;
        if(e.target.closest('.filters, .list') || (this.fs.on && e.target.closest('.srch'))){
          odNeed("premises"); e.preventDefault(); e.stopImmediatePropagation();
        }
      }, true));
    }
    const changed = () => { this.showAll = false; this.saveFinder(); this.update(); };
    const tog = this.root.querySelector('[data-f="tog"]');
    if(tog) tog.onclick = () => {
      this.fs.on = !this.fs.on; this.deselect(); changed();
      if(this === cityMapPage && page === "map" && typeof openRoute === "function") openRoute(this.fs.on ? "expansion/finder" : "map", {scroll: false});
      else if(this === cityMapPage && page === "map" && typeof routeSync === "function") routeSync();
    };
    if(!premises()) return;
    this.root.querySelectorAll('.fchip.cat').forEach(chip => chip.onclick = () => {
      this.fs.cat = chip.dataset.cat; this.fs.type = ""; this.fs.layouts = [];
      if(!this.fs.sortPicked) this.fs.sort = this.sortKeys()[0];
      this.clampSort();
      changed();
    });
    const type = this.root.querySelector('[data-f="type"]');
    if(type) type.onchange = e => { this.fs.type = e.target.value; changed(); };
    this.root.querySelectorAll('.fchip.show').forEach(chip => chip.onclick = () => {
      if(this.fs.show === chip.dataset.show) return;
      this.fs.show = chip.dataset.show; this.deselect(); changed();
    });
    this.root.querySelectorAll('.fchip.hd').forEach(chip => chip.onclick = () => {
      const all = this.hoodList(), h = chip.dataset.h;
      let picked = this.fs.hoods ? this.fs.hoods.slice() : all.slice();
      picked = picked.includes(h) ? picked.filter(x => x !== h) : [...picked, h];
      this.fs.hoods = picked.length === all.length ? null : picked;
      changed();
    });
    this.root.querySelector('[data-f="layouts"]').onclick = e => mapLayoutOpen(this, e.currentTarget);
    this.root.querySelectorAll('.fchip.num input').forEach(input => input.oninput = () => {
      this.fs[input.dataset.f] = Math.max(0, +input.value || 0); changed();
    });
    const saved = this.root.querySelector('.fsaved');
    if(!saved) return;
    saved.addEventListener('click', e => {
      const use = e.target.closest('[data-saved]'), drop = e.target.closest('[data-unsave]');
      if(use) this.applySaved(use.dataset.saved);
      else if(drop){
        const keys = document.activeElement === drop;
        this.unsaveSearch(drop.dataset.unsave); this.update();
        if(keys) saved.querySelector('[data-saved], [data-f="save"]')?.focus();
      }
      else if(e.target.closest('[data-f="save"]')) this.naming() ? this.commitNaming(false) : this.openNaming();
      else if(e.target.closest('[data-f="cancel"]')) this.closeNaming(true);
    });
    saved.addEventListener('input', e => { if(e.target.closest('[data-f="name"]')) this.paintSaved(); });
    saved.addEventListener('keydown', e => {
      if(!e.target.closest('[data-f="name"]')) return;
      if(e.key === 'Enter'){ e.preventDefault(); this.commitNaming(true); }
      if(e.key === 'Escape'){ e.preventDefault(); e.stopPropagation(); this.closeNaming(true); }
    });
  }
  sortKeys(cat = this.fs.cat, show = this.fs.show){
    if(cat === 'warehouse' && this.planning) return ['rent', 'm2', 'deposit'];
    const costs = show === 'sale' ? ['deposit', 'takeoverPrice', 'buildingPrice']
      : show === 'takeover' ? ['takeoverPrice', 'buildingPrice'] : ['deposit'];
    return cat === 'warehouse' ? ['m2', 'traffic', 'cap', ...costs] : ['score', 'traffic', 'demand', 'm2', 'cap', ...costs];
  }
  catTypes(cat = this.fs.cat){
    const types = new Map();
    Object.values(premises()?.demand || {}).forEach(list =>
      list.forEach(d => { if(d.category === cat) types.set(d.slug, d.type); }));
    return types;
  }
  clampSort(){
    const keys = this.sortKeys();
    if(!keys.includes(this.fs.sort)){ this.fs.sort = keys[0]; this.fs.sortPicked = false; }
  }
  sortBy(key){
    if(!premises()) return;
    if(this.saleView()){
      this.fs.saleSort = this.fs.saleSort === key ? 'price' : finderSaleSort(key);
      this.showAll = false; this.saveFinder(); this.update();
      return;
    }
    this.fs.sort = this.fs.sort === key ? this.sortKeys()[0] : key;
    this.fs.sortPicked = this.fs.sort !== this.sortKeys()[0];
    this.showAll = false; this.saveFinder(); this.update();
  }
  finderStore(){ const who = mapCharacter(); return who ? `${FINDER_KEY}:${who}` : null; }
  loadFinder(){
    if(this.planning) return;
    const who = mapCharacter();
    if(this.fsCharacter === who) return;
    this.fsCharacter = who;
    this.fs = finderDefaults();
    const store = this.finderStore(); if(!store) return;
    const saved = rememberedJson(store);
    try{
      this.fs = keptRecord(saved, FINDER_KEPT, this.fs);
      if(typeof saved?.sortPicked !== "boolean") this.fs.sortPicked = this.fs.sort !== this.sortKeys()[0];
    }catch(e){}
  }
  saveFinder(){
    if(!premises()) return;
    if(this.planning) return;
    const store = this.finderStore(); if(!store) return;
    const filters = finderPick(this.fs);
    rememberJson(store, filters);
    finderStateRemember(this);
  }
  setFinder(preset = {}){
    this.loadFinder();
    this.fs = {...this.fs, on:true, show:'rent', saleSort:'price', layouts:[], minM2:0, maxM2:0, minCap:0, maxCap:0, minTraffic:0, ...preset};
    this.fs.sort = this.fs.cat === 'warehouse' ? 'm2' : 'score'; this.fs.sortPicked = false;
    finderStateRemember(this);
    this.saveFinder();
    this.selected = null; this.showAll = false;
    finderPickRemember(this);
    this.ready.then(ok => { if(ok) this.update(); });
  }
  planState(preset = {}){
    const fs = {...finderDefaults(), ...preset, on:true, show:'rent', layouts:[], sortPicked:false};
    if(!FINDER_CATS.includes(fs.cat)) fs.cat = "retail";
    fs.type = typeof fs.type === "string" ? fs.type : "";
    fs.hoods = Array.isArray(fs.hoods) && fs.hoods.length ? fs.hoods.slice() : null;
    fs.sort = this.sortKeys(fs.cat, fs.show)[0];
    return fs;
  }
  planFor(preset = {}){
    if(!this.planning) return;
    const next = this.planState(preset), was = this.planState(this.planning.preset);
    const same = next.cat === was.cat && next.type === was.type && JSON.stringify(next.hoods) === JSON.stringify(was.hoods);
    this.planning.preset = preset;
    if(same){ this.ready.then(ok => { if(ok){ this.update(); this.wakeBall(); } }); return; }
    this.fs = next;
    this.selected = null; this.onSettled = null; this.showAll = false;
    if(this.root.contains(document.activeElement)) document.activeElement.blur?.();
    this.ready.then(ok => {
      if(!ok) return;
      this.root.querySelectorAll('.places, .places .list').forEach(el => { el.scrollTop = 0; });
      this.update(); this.reset(true); this.wakeBall();
    });
  }
  savedFilters(s){
    const f = finderPick({...finderDefaults(), ...s.filters}), all = this.hoodList();
    let hoods = Array.isArray(f.hoods) ? f.hoods.filter(h => all.includes(h)) : null;
    if(hoods && hoods.length === all.length) hoods = null;
    const limit = v => { const n = Math.max(0, +v || 0); return Number.isFinite(n) ? n : 0; };
    const cat = FINDER_CATS.includes(f.cat) ? f.cat : "retail";
    const show = FINDER_SHOWS.includes(f.show) ? f.show : "rent";
    const keys = this.sortKeys(cat, show), sort = keys.includes(f.sort) ? f.sort : keys[0];
    return {...f, hoods, cat, sort, sortPicked: sort === keys[0] ? false : !!f.sortPicked,
      type: this.catTypes(cat).has(f.type) ? f.type : "",
      show,
      minM2: limit(f.minM2), maxM2: limit(f.maxM2), minCap: limit(f.minCap), maxCap: limit(f.maxCap),
      minTraffic: limit(f.minTraffic),
      layouts: this.layoutKeys(cat).length < 2 || !Array.isArray(f.layouts) ? []
        : f.layouts.filter(c => this.layoutKeys(cat).includes(c))};
  }
  savedKey(f){
    const {sortPicked, ...shown} = finderPick(f);
    if(shown.show === "sale") delete shown.sort;
    else delete shown.saleSort;
    return JSON.stringify({...shown, hoods: shown.hoods ? shown.hoods.slice().sort() : null,
      layouts: (shown.layouts || []).slice().sort()});
  }
  savedOn(){
    const now = this.savedKey(this.fs), list = finderSaved();
    const same = list.map((s, i) => this.savedKey(this.savedFilters(s)) === now ? i : -1).filter(i => i >= 0);
    const used = list.findIndex(s => s.name === this.savedUsed);
    return same.includes(used) ? used : same.length ? same[0] : -1;
  }
  applySaved(name){
    const s = finderSaved().find(x => x.name === name); if(!s) return;
    this.savedUsed = s.name;
    const f = this.savedFilters(s);
    if(f.show === "sale"){ f.sort = this.fs.sort; f.sortPicked = this.fs.sortPicked; }
    else f.saleSort = this.fs.saleSort;
    this.fs = {...this.fs, ...f, on:true};
    if(f.show !== "sale") this.clampSort();
    this.showAll = false; this.deselect(); this.saveFinder(); this.update();
  }
  saveSearch(name){
    name = String(name || "").trim().slice(0, 24);
    if(!name) return;
    const list = finderSaved().slice(), exact = list.findIndex(s => s.name === name);
    const at = exact >= 0 ? exact : list.findIndex(s => s.name.toLowerCase() === name.toLowerCase());
    const entry = {name, filters: finderPick(this.fs)};
    if(at >= 0) list[at] = entry;
    else if(list.length < FINDER_SAVED_MAX) list.push(entry);
    else return false;
    this.savedUsed = name;
    finderKeepSaved(list);
    return true;
  }
  unsaveSearch(name){
    if(this.savedUsed === name) this.savedUsed = null;
    finderKeepSaved(finderSaved().filter(s => s.name !== name));
  }
  typeName(slug){
    return slug ? Object.values(premises()?.demand || {}).flat().find(d => d.slug === slug)?.type || "" : "";
  }
  savedName(){
    const f = this.fs, taken = new Set(finderSaved().map(s => s.name.toLowerCase()));
    const base = `${this.typeName(f.type) || (FINDER_CATS.includes(f.cat) ? mapKindName(f.cat) : "") || tt("map.saved.search", "Search")}${
      f.hoods && f.hoods.length ? ` · ${f.hoods.map(hoodTag).join(" ")}` : ""}`.slice(0, 20);
    let name = base;
    for(let n = 2; taken.has(name.toLowerCase()); n++) name = `${base} ${n}`;
    return name;
  }
  savedTip(s){
    const f = this.savedFilters(s), type = this.typeName(f.type);
    return [type ? tt("map.saved.tip.type", "{kind}: {type}", {kind: mapKindName(f.cat), type}) : mapKindName(f.cat),
      finderShowName(f.show),
      f.hoods ? f.hoods.map(hoodTag).join(" ") || tt("map.saved.tip.nohood", "no neighbourhood") : tt("map.saved.tip.allhoods", "every neighbourhood"),
      finderRange("m2", f.minM2, f.maxM2), finderRange("cap", f.minCap, f.maxCap),
      f.minTraffic ? tt("map.saved.tip.traffic", "traffic ≥ {n}", {n: f.minTraffic}) : "",
      f.layouts.length ? tt("map.saved.tip.layout", "layout {codes}", {codes: f.layouts.join(" ")}) : "",
      f.show === "sale" ? (f.saleSort === "payback" ? tt("map.saved.tip.payback", "by payback")
        : f.saleSort === 'takeoverPrice' ? tt("map.saved.tip.sort", "by {sort}", {sort: finderSortName(f.saleSort)}) : "")
        : tt("map.saved.tip.sort", "by {sort}", {sort: finderSortName(f.sort)})].filter(Boolean).join(" · ");
  }
  naming(){ const f = this.root.querySelector('.fsaved .fname'); return !!f && !f.hidden; }
  openNaming(){
    const field = this.root.querySelector('.fsaved .fname');
    if(!field || finderSaved().length >= FINDER_SAVED_MAX) return;
    const input = field.querySelector('input');
    field.hidden = false;
    this.root.querySelector('.fsaved [data-f="cancel"]').hidden = false;
    this.root.querySelector('.fsaved .fsaved-new').classList.add('naming');
    input.value = this.savedName();
    input.focus(); input.select();
  }
  closeNaming(focus = false){
    const field = this.root.querySelector('.fsaved .fname'); if(!field) return;
    field.hidden = true; field.querySelector('input').value = "";
    this.root.querySelector('.fsaved [data-f="cancel"]').hidden = true;
    this.root.querySelector('.fsaved .fsaved-new').classList.remove('naming');
    this.paintSaved();
    if(focus) this.root.querySelector('.fsaved [data-f="save"]:not([hidden])')?.focus();
  }
  commitNaming(keys){
    const input = this.root.querySelector('.fsaved [data-f="name"]'), name = input.value;
    if(!name.trim()){ this.closeNaming(true); return; }
    if(!this.saveSearch(name)){
      this.paintSaved();
      input.focus();
      if(typeof showTip === "function") showTip(input.closest('.fname'));
      return;
    }
    this.closeNaming();
    this.update();
    const save = this.root.querySelector('.fsaved [data-f="save"]');
    if(keys || save.hidden) this.root.querySelector('.fsaved .fsaved-list .fchip.on')?.focus();
  }
  paintSaved(){
    const host = this.root.querySelector('.fsaved-list'); if(!host) return;
    const list = finderSaved(), on = this.savedOn(), full = list.length >= FINDER_SAVED_MAX, naming = this.naming();
    this.root.querySelector('.fsaved [data-f="save"]').hidden = full && !naming;
    const field = this.root.querySelector('.fsaved .fname'), input = field.querySelector('input');
    const typed = input.value.trim().toLowerCase();
    const warn = full && naming && !!typed && !list.some(s => s.name.toLowerCase() === typed);
    field.classList.toggle('full', warn);
    if(warn){
      field.dataset.tip = tt("map.saved.full", "Eight searches at most. Delete one to save a new name, or reuse a name to replace that search.");
      input.setAttribute('aria-invalid', 'true');
    } else {
      delete field.dataset.tip; input.removeAttribute('aria-invalid');
      if(typeof hideTip === "function") hideTip(field);
    }
    const sig = JSON.stringify([list.map(s => [s.name, this.savedTip(s)]), on, ttLang]);
    if(host === this.savedHost && sig === this.savedSig) return;
    this.savedHost = host; this.savedSig = sig;
    host.innerHTML = list.map((s, i) => `<span class="fsave"><button type="button" class="fchip${i === on ? ' on' : ''}" data-saved="${attr(s.name)}" aria-pressed="${i === on}" data-tip="${attr(this.savedTip(s))}">${ssEsc(s.name)}</button><button type="button" class="fdel" data-unsave="${attr(s.name)}" aria-label="${attr(tt("map.saved.delete", "Delete the saved search {name}", {name: s.name}))}">${ICON.x}</button></span>`).join('');
  }
  fitFor(b){
    const none = {demand:null, fit:null, slug:null, score:null, rivals:null, mine:null, list:[], rank:null};
    const P = premises(); if(!P || this.fs.cat === 'warehouse') return none;
    const list = (P.demand[b.hood] || []).filter(d => d.category === this.fs.cat)
      .slice().sort((x, y) => y.demand - x.demand);
    const d = this.fs.type ? list.find(x => x.slug === this.fs.type) : list[0];
    if(!d) return none;
    return {demand:d.demand, fit:d.type, slug:d.slug, score:Math.round(b.traffic * d.demand / 100),
      rivals:this.countHere(b.hood, d.slug, 'rival', b.key), mine:this.countHere(b.hood, d.slug, 'mine', b.key),
      list, rank:list.indexOf(d) + 1};
  }
  countHere(hood, slug, status, self){
    const P = premises(); if(!P) return 0;
    if(!this.counts) this.counts = new Map();
    const key = `${status}|${hood}|${slug}`;
    if(!this.counts.has(key)) this.counts.set(key, P.buildings.filter(b =>
      b.hood === hood && b.status === status && b.occupant?.typeSlug === slug).map(b => b.key));
    const keys = this.counts.get(key);
    return keys.length - (keys.includes(self) ? 1 : 0);
  }
  saleView(){ return this.fs.show === 'sale'; }
  candidate(b){
    return this.fs.show === 'rent' ? OpenStoreModel.availablePremises(b)
      : this.fs.show === 'takeover' ? b.status === 'rival' : false;
  }
  finderRows(){
    const P = premises(), fs = this.fs;
    if(!P) return [];
    const out = [];
    for(const b of P.buildings){
      if(b.type !== fs.cat) continue;
      if(!this.candidate(b)) continue;
      if(!this.hoodOn(b.hood) || !this.layoutOn(b.layout) || b.traffic < fs.minTraffic) continue;
      if(!finderFits(b.m2, fs.minM2, fs.maxM2)) continue;
      if(!finderFits(b.cap, fs.minCap, fs.maxCap)) continue;
      const loc = this.assets.byKey.get(b.key);
      out.push({key:b.key, address:b.address, hood:b.hood, bld:b, f:this.fitFor(b), region:loc?.region, bounds:loc?.bounds});
    }
    const value = r => fs.sort === 'traffic' ? r.bld.traffic : fs.sort === 'demand' ? r.f.demand
      : fs.sort === 'cap' ? r.bld.cap : fs.sort === 'deposit' ? OpenStoreModel.leaseDeposit(r.bld)
      : fs.sort === 'takeoverPrice' ? r.bld.takeoverPrice
      : fs.sort === 'buildingPrice' ? this.listings?.get(r.key)?.price
      : fs.sort === 'rent' ? r.bld.rent : fs.sort === 'm2' ? r.bld.m2 : r.f.score;
    const dir = ['deposit', 'rent', 'takeoverPrice', 'buildingPrice'].includes(fs.sort) ? -1 : 1;
    out.sort((a, b) => {
      const x = value(a), y = value(b);
      if(x == null || y == null) return (x == null) - (y == null) || b.bld.traffic - a.bld.traffic;
      return dir * (y - x) || b.bld.traffic - a.bld.traffic;
    });
    return out;
  }
  saleRows(){
    const P = premises(), fs = this.fs; if(!P) return [];
    return P.forSale.filter(s => {
      if(!this.hoodOn(s.hood) || !this.saleKind(s) || !this.layoutOn(s.layout)) return false;
      const b = this.sites?.get(s.key);
      return finderFits(b?.traffic, fs.minTraffic, 0) && finderFits(s.m2, fs.minM2, fs.maxM2)
        && finderFits(b?.cap, fs.minCap, fs.maxCap);
    }).sort((a, b) => (fs.saleSort === "payback"
      ? (a.payback ?? Infinity) - (b.payback ?? Infinity)
      : fs.saleSort === 'takeoverPrice'
      ? (finderTakeoverPrice(this.sites?.get(a.key)) ?? Infinity) - (finderTakeoverPrice(this.sites?.get(b.key)) ?? Infinity)
      : 0) || a.price - b.price)
      .map(s => { const loc = this.assets.byKey.get(s.key); return {...s, region:loc?.region, bounds:loc?.bounds}; });
  }
  saleKind(s){ return (this.sites?.get(s.key)?.type ?? s.type) === this.fs.cat; }
  finderPhoneFact(b, fac = false){
    if(!b || (!fac && b.cap == null)) return '';
    const n = fac ? (b.rent != null ? fmt(b.rent) : '—') : capText(b.cap);
    const line = fac ? tt("map.fr.phone.rent", "Rent: {n}", {n})
      : tt("map.fr.phone.cap", "Building capacity: {n}", {n});
    return `<span class="fr-phone-fact">${ssEsc(line)}</span>`;
  }
  finderList(rows){
    const fs = this.fs, wh = fs.cat === 'warehouse', fac = wh && !!this.planning, takeover = fs.show === 'takeover';
    const grid = (fac ? ' wh fpw' : wh ? ' wh' : '') + (takeover ? ' fr-takeover fr-costs' : '');
    const address = tt("map.col.address", "Address"), m2 = tt("map.unit.m2", "m²"), traffic = tt("map.col.traffic", "Traffic");
    const cap = tt("map.col.cap", "Cap"), upfront = tt("map.col.upfront", "Upfront");
    const cost = takeover ? ['takeoverPrice', takeoverLabel()] : ['deposit', upfront];
    const cols = fac ? [["","#"],["",""],["",address],["m2",m2],["",tt("map.col.vehicles", "Vehicles")],["",""],["rent",tt("map.col.rent", "Rent")],["deposit",upfront]]
      : wh ? [["","#"],["",""],["",address],["m2",m2],["traffic",traffic],["",""],["cap",cap],cost]
                    : [["","#"],["",""],["",address],["score",tt("map.col.score", "Score")],["traffic",traffic],["demand",tt("map.col.demand", "Demand")],["m2",m2],["cap",cap],cost];
    if(takeover) cols.push(['buildingPrice', buildingPriceLabel()]);
    const head = `<div class="fhead${grid}">${cols.map(([key, label]) => key
      ? `<span data-s="${key}" role="button" tabindex="0" class="${key === fs.sort ? 'on' : ''}"${key === 'takeoverPrice' ? ` data-tip="${attr(takeoverNote())}"` : key === 'buildingPrice' ? ` data-tip="${attr(buildingPriceNote(true))}"` : ''}>${ssEsc(label)}</span>`
      : `<span>${ssEsc(label)}</span>`).join('')}</div>`;
    const scale = pick => {
      const seen = rows.map(pick).filter(v => v != null);
      const lo = Math.min(...seen), hi = Math.max(...seen);
      return (v, top) => v == null || hi === lo ? '' : ` style="background:${shadeScore((v - lo) / (hi - lo), top)}"`;
    };
    const lead = scale(r => wh ? r.bld.m2 : r.f.score), byTraffic = scale(r => r.bld.traffic), byDemand = scale(r => r.f.demand);
    return head + rows.map((r, i) => {
      const b = r.bld, f = r.f;
      const costCell = takeover
        ? finderTakeoverCell(b) + finderBuildingCell(this.listings?.get(b.key))
        : `<span class="v dep" data-tip="${attr(depositNote(b))}">${OpenStoreModel.leaseDeposit(b) != null ? ssEsc(fmt(OpenStoreModel.leaseDeposit(b))) : '—'}</span>`;
      const company = b.status === 'rival' ? rivalName(b.occupantRival) : null;
      const what = b.status === 'rival' && b.occupant ? `${b.occupant.name} · ${b.occupant.type}${company ? ` · ${company}` : ''}`
        : f.fit && !fs.type ? tt("map.list.bestfit", "best fit: {type}", {type: f.fit}) : hoodName(b.hood);
      const sub = (OpenStoreModel.emptyLease(b) ? tt("map.list.rentedEmpty", "Already rented · empty · {detail}", {detail: what}) : what) + (f.rivals != null ? ` · ${tt("map.list.rivals", {one: "{n} rival", other: "{n} rivals"}, {n: f.rivals})}` : '');
      const numbers = fac
        ? `<span class="v">${num(b.m2)}</span><span class="v">${b.size === 'H' ? 1 : 2}</span><span class="v"></span>`
        : wh
        ? `<span class="v sc sh"${lead(b.m2, SHADE_LEAD)}>${num(b.m2)}</span><span class="v sh"${byTraffic(b.traffic, SHADE_SIDE)}>${b.traffic}</span><span class="v"></span>`
        : `<span class="v sc sh"${lead(f.score, SHADE_LEAD)}>${f.score ?? '—'}</span><span class="v sh"${byTraffic(b.traffic, SHADE_SIDE)}>${b.traffic}</span><span class="v sh"${byDemand(f.demand, SHADE_SIDE)}>${f.demand ?? '—'}</span><span class="v m2">${num(b.m2)}</span>`;
      return `<button type="button" class="place fr${grid}${b.status === 'rival' ? ' buy' : ''}${r.key === this.selected ? ' on' : ''}" data-pick="${ssEsc(r.key)}" aria-pressed="${r.key === this.selected}"><span class="rk"><i></i>${i + 1}</span><span class="hood"${hoodColorAttr(b.hood)}>${ssEsc(hoodTag(b.hood))}</span><span class="nm">${ssEsc(b.address)}<small>${this.layoutTag(b)}${ssEsc(sub)}</small>${this.finderPhoneFact(b, fac)}</span>${numbers}${fac ? `<span class="v cap">${b.rent != null ? ssEsc(fmt(b.rent)) : '—'}</span>` : `<span class="v cap">${ssEsc(capText(b.cap))}</span>`}${costCell}</button>`;
    }).join('');
  }
  saleList(rows){
    return `<div class="fhead sale fr-costs"><span></span><span>${ssEsc(tt("map.col.address", "Address"))}</span><span>${ssEsc(tt("map.col.type", "Type"))}</span><span>${
      ssEsc(tt("map.unit.m2", "m²"))}</span><span data-s="takeoverPrice" role="button" tabindex="0" class="${this.fs.saleSort === 'takeoverPrice' ? 'on' : ''}" data-tip="${attr(takeoverNote())}">${ssEsc(takeoverLabel())}</span><span data-s="price" role="button" tabindex="0" class="${this.fs.saleSort === 'price' ? 'on' : ''}" data-tip="${attr(buildingPriceNote(true))}">${ssEsc(buildingPriceLabel())}</span><span data-s="payback" role="button" tabindex="0" class="${this.fs.saleSort === 'payback' ? 'on' : ''}" data-tip="${attr(tt("map.col.payback.tip2", "The price over a day's rent at the best price, full, plus any rent it saves you, less property tax"))}">${ssEsc(tt("map.col.payback", "Payback"))}</span></div>`
      + rows.map(s => `<button type="button" class="place fr sale fr-costs${s.key === this.selected ? ' on' : ''}" data-pick="${ssEsc(s.key)}" aria-pressed="${s.key === this.selected}"><span class="hood"${hoodColorAttr(s.hood)}>${ssEsc(hoodTag(s.hood))}</span><span class="nm">${ssEsc(s.address)}<small>${this.layoutTag(s)}${ssEsc(hoodName(s.hood))}</small>${this.finderPhoneFact(this.sites?.get(s.key))}</span><span class="v t">${ssEsc(typeLabel(s.type))}</span><span class="v">${num(s.m2)}</span>${finderTakeoverCell(this.sites?.get(s.key))}${finderBuildingCell(s)}<span class="v pb">${s.payback == null ? '—' : ssEsc(tt("map.payback.days", "{n} d", {n: num(s.payback)}))}</span></button>`).join('');
  }
  paintFacts(key, focusGrow = false){
    const card = this.card, st = card.querySelector('.st'), facts = card.querySelector('.facts'), fit = card.querySelector('.fit');
    const b = this.sites?.get(key);
    st.hidden = facts.hidden = fit.hidden = card.querySelector('.why').hidden = true;
    if(!b) return;
    st.hidden = facts.hidden = false;
    st.className = `st ${b.status === 'rival' ? 'rival' : b.status === 'mine' ? 'mine' : b.status === 'vacant' ? 'vacant' : 'na'}`;
    st.innerHTML = `<i></i>${ssEsc(finderStatus(b))}`;
    const fact = (label, value, cls = "") => `<span${cls}>${ssEsc(label)}<b>${value}</b></span>`;
    facts.innerHTML = fact(tt("map.fact.owner", "Owner"), this.ownerOf(b), ' class="wide"')
      + fact(tt("map.fact.renter", "Renter"), this.renterOf(b), ' class="wide"')
      + fact(`${typeLabel(b.type)} ${b.size || ''}`.trim(), ssEsc(tt("map.fact.m2", "{n:,} m²", {n: Number(b.m2)})))
      + fact(tt("map.fact.traffic", "Foot traffic"), b.traffic)
      + fact(tt("map.fact.cap", "Building capacity"), ssEsc(capText(b.cap)))
      + fact(tt("map.fact.rent", "Est. rent / day"), b.rent != null ? ssEsc(fmt(b.rent)) : '—')
      + fact(tt("map.fact.deposit", "Deposit"), b.deposit != null ? ssEsc(fmt(b.deposit)) : '—')
      + (b.status === 'rival' ? fact(takeoverLabel(), b.takeoverPrice == null ? '—' : ssEsc(fmt(b.takeoverPrice)), ` class="wide fr-takeover-fact" tabindex="0" data-tip="${attr(takeoverNote(b))}"`) : '')
      + (b.status === 'rival' || this.listings?.has(key) ? fact(buildingPriceLabel(), this.listings?.get(key)?.price == null ? '—' : ssEsc(fmt(this.listings.get(key).price)), ` class="wide fr-building-fact" tabindex="0" data-tip="${attr(buildingPriceNote(this.listings?.has(key)))}"`) : '');
    if(!this.finderOn() || this.saleView() || b.type !== this.fs.cat || !this.candidate(b)) return;
    const f = this.fitFor(b);
    fit.hidden = false;
    fit.innerHTML = f.fit ? tt("map.fit.in", "<b>{type}</b> in {hood}", {type: ssEsc(f.fit), hood: ssEsc(hoodName(b.hood))})
      : ssEsc(tt("map.fit.none", "No demand reading for this category here."));
    const why = card.querySelector('.why');
    why.hidden = !f.fit;
    if(f.fit) why.textContent = this.whyRanked(b, f);
    const stat = (v, lab, cls = "") => `<div class="num"><b class="mono${cls}">${v}</b><span>${ssEsc(lab)}</span></div>`;
    const demand = f.slug && !this.planning
      ? `<a class="num mf-grow" href="#secMarket" data-grow="${ssEsc(f.slug)}" data-tip="${
          ssEsc(tt("map.demand.tip", "{type} in every neighbourhood, on Expansion › Demand", {type: f.fit}))}"><b class="mono">${f.demand}</b><span>${
          ssEsc(tt("map.stat.demandgo", "demand ›"))}</span></a>`
      : stat(f.demand, tt("map.stat.demand", "demand"));
    const traffic = tt("map.stat.traffic", "traffic");
    card.querySelector('.nums').innerHTML = f.score != null
      ? stat(f.score, tt("map.stat.score", "score"), ' sc') + stat(b.traffic, traffic) + demand
      : stat(num(b.m2), tt("map.unit.m2", "m²")) + stat(b.traffic, traffic);
    const grow = card.querySelector('.mf-grow');
    if(grow) grow.onclick = e => { e.preventDefault(); showGrowthRow(grow.dataset.grow); };
    if(grow && focusGrow) grow.focus({preventScroll: true});
  }
  ownerOf(b){
    return b.owner === 'you' ? ssEsc(tt("map.owner.you", "You"))
      : b.owner === 'rival' ? rivalTag(b.ownerRival, 'start')
      : b.owner === 'city' ? ssEsc(tt("map.owner.city", "The city")) : '—';
  }
  renterOf(b){
    const who = b.occupant;
    if(b.status === 'mine') return who?.name ? tt("map.renter.mine", "{name} (you)", {name: this.planning ? ssEsc(who.name) : siteLink({key: b.key, name: who.name}, who.name)})
      : ssEsc(tt("map.owner.you", "You"));
    if(!who) return ssEsc(tt("map.renter.none", "Nobody"));
    const name = ssEsc(who.name || mapUnnamed()), kind = ssEsc(who.type || mapBusiness());
    return b.status === 'rival' ? tt("map.renter.rival", "{name} · {type} ({company})", {name, type: kind, company: rivalTag(b.occupantRival, 'inline')})
      : b.status === 'service' ? tt("map.renter.service", "{name} · {type} (game service)", {name, type: kind})
      : `${name} · ${kind}`;
  }
  whyRanked(b, f){
    const rivals = f.mine
      ? tt("map.why.rivals.mine", {one: "{n} rival {type} and {m} of your own", other: "{n} rival {type}s and {m} of your own"}, {n: f.rivals, type: f.fit, m: f.mine})
      : tt("map.why.rivals", {one: "{n} rival {type}", other: "{n} rival {type}s"}, {n: f.rivals, type: f.fit});
    const hood = hoodName(b.hood), kind = mapKindWord(this.fs.cat);
    const first = this.fs.type
      ? tt("map.why.type", "{type} demand in {hood} is {d} ({rank}), with {rivals} in the neighbourhood.", {type: f.fit, hood, d: f.demand, rivals,
          rank: tt("map.why.rank", {one: "{r} of {n} {kind} type here", other: "{r} of {n} {kind} types here"}, {r: f.rank, n: f.list.length, kind})})
      : f.list.length > 1
        ? tt("map.why.best.next", "{type} is the strongest {kind} demand in {hood} at {d}, with {rivals} there; next: {next}.", {type: f.fit, kind, hood, d: f.demand, rivals,
            next: f.list.slice(1, 3).map(d => `${d.type} ${d.demand}`).join(', ')})
        : tt("map.why.best", "{type} is the strongest {kind} demand in {hood} at {d}, with {rivals} there.", {type: f.fit, kind, hood, d: f.demand, rivals});
    return `${first} ${tt("map.why.score", "Score {s} = traffic {t} × demand {d} ÷ 100.", {s: f.score, t: b.traffic, d: f.demand})}`;
  }
  finderOn(){ return !!(this.panel && this.fs.on && (premises() || odOnDemand())); }
  paintControls(){
    const P = premises(); if(!this.panel) return;
    this.clampSort();
    const on = this.finderOn();
    this.root.classList.toggle('finder', on);
    this.citymap.classList.toggle('finder', on);
    this.stage.classList.toggle('finder', on);
    this.stage.classList.toggle('panel', on);
    if(!P) return;
    const mark = (el, chosen) => { if(!el) return; el.classList.toggle('on', !!chosen); el.setAttribute('aria-pressed', String(!!chosen)); };
    const tog = this.root.querySelector('[data-f="tog"]');
    mark(tog, on);
    if(tog) tog.dataset.tip = on ? tt("map.finder.tip.on", "Find a location is on: the list ranks premises you could take. Click to go back to the plain map.")
      : tt("map.finder.tip.off", "Find a location: rank premises you could take by the neighbourhood's demand and the building's foot traffic. Click to switch it on.");
    this.root.querySelector('.filters .why').dataset.tip = `${finderWhy()} ${rentNote()}`;
    this.root.querySelectorAll('.fchip.cat').forEach(chip => mark(chip, chip.dataset.cat === this.fs.cat));
    const select = this.root.querySelector('[data-f="type"]');
    const fixed = this.root.querySelector('.fplan-type');
    if(fixed) fixed.textContent = this.typeName(this.fs.type) || (typeof gameName === "function" && this.fs.type && gameName(this.fs.type)) || mapKindName(this.fs.cat);
    if(select){
      const types = this.catTypes(this.fs.cat);
      const options = [...types].sort((a, b) => mapCompare(a[1], b[1]));
      if(this.fs.type && !types.has(this.fs.type)) this.fs.type = "";
      const html = `<option value="">${ssEsc(MAP_WORDS.anyType)}</option>` + options.map(([slug, label]) =>
        `<option value="${attr(slug)}"${slug === this.fs.type ? ' selected' : ''}>${ssEsc(label)}</option>`).join('');
      if(select.typesHtml !== html){ select.innerHTML = html; select.typesHtml = html; }
      if(select.value !== this.fs.type) select.value = this.fs.type;
      select.disabled = !options.length;
      select.closest('.fsel').classList.toggle('on', !!this.fs.type);
    }
    this.root.querySelector('.frow.ftype').hidden = this.saleView();
    const counts = {rent:0, takeover:0};
    P.buildings.forEach(b => { if(b.type !== this.fs.cat) return;
      if(OpenStoreModel.availablePremises(b)) counts.rent++; else if(b.status === 'rival') counts.takeover++; });
    this.root.querySelectorAll('.fchip.hd').forEach(chip => mark(chip, this.hoodOn(chip.dataset.h)));
    this.root.querySelectorAll('.fchip.num').forEach(box => {
      const input = box.querySelector('input'), v = String(this.fs[input.dataset.f] || 0);
      if(input.value !== v && document.activeElement !== input) input.value = v;
      box.classList.toggle('on', +v > 0);
    });
    this.paintLayouts();
    this.root.querySelectorAll('.fchip.show').forEach(chip => {
      const key = chip.dataset.show;
      chip.dataset.tip = finderShowTip(key);
      chip.querySelector('b').textContent = key === 'sale'
        ? P.forSale.filter(s => this.saleKind(s)).length : counts[key];
      mark(chip, this.fs.show === key);
    });
    this.paintSaved();
  }
  paintLayouts(){
    const row = this.root.querySelector('.flayout'); if(!row) return;
    if(!premises()){ if(mapLayoutView === this) mapLayoutUi?.close(false); return; }
    const keys = this.layoutKeys();
    this.fs.layouts = keys.length < 2 ? [] : (this.fs.layouts || []).filter(c => keys.includes(c));
    row.hidden = keys.length < 2;
    const button = row.querySelector('[data-f="layouts"]');
    const label = this.fs.layouts.length ? this.fs.layouts.join(', ') : MAP_WORDS.anyLayout;
    button.querySelector('span').textContent = label;
    button.classList.toggle('on', !!this.fs.layouts.length);
    button.setAttribute('aria-label', tt("map.layouts.chosen", "Layouts: {layouts}", {layouts:label}));
    button.title = label;
    if(mapLayoutView === this) mapLayoutPaint();
  }
  toggleFullscreen(){
    const box = this.citymap; if(!box) return;
    if(document.fullscreenElement === box) document.exitFullscreen?.();
    else box.requestFullscreen?.().catch(() => {});
  }
  stageRect(){ return this.rect || (this.rect=this.svg.getBoundingClientRect()); }
  hasPanel(){ return this.finderOn() && !this.narrow; }
  panelWidth(){
    const panel = this.hasPanel() && this.root.querySelector('.places');
    return panel ? this.stageRect().right - panel.getBoundingClientRect().left : 0;
  }
  freeWidth(){ const r = this.stageRect(); return Math.max(120, r.width - this.panelWidth()); }
  fitBox(bounds){
    const r = this.stageRect(); if(!r.width || !r.height) return [...this.assets.viewBox];
    const free = this.freeWidth(), [bx, by, bw, bh] = bounds;
    const s = Math.min(free / bw, r.height / bh) * .96;
    return [bx + bw/2 - (free/2)/s, by + bh/2 - (r.height/2)/s, r.width/s, r.height/s];
  }
  scale(){ const r = this.stageRect(); return this.box ? Math.min(r.width / this.box[2], r.height / this.box[3]) : 1; }
  cityScale(){ const r = this.stageRect(), b = this.fitBox(this.assets.viewBox); return Math.min(r.width / b[2], r.height / b[3]); }
  proj(x, y){
    const r = this.stageRect(), [bx, by, w, h] = this.box, s = this.scale();
    return {x:(r.width - w*s)/2 + (x-bx)*s, y:(r.height - h*s)/2 + (y-by)*s};
  }
  onWholeCity(){
    const at = this.goal ? this.goal.to : this.box, city = this.cityBox;
    return !at || !!city && at.every((v, i) => Math.abs(v - city[i]) < .01);
  }
  refit(){ if(!this.box || !this.selected && this.onWholeCity()) this.reset(); }
  reset(animate = false){
    this.rect = null;
    const box = this.fitBox(this.assets.viewBox);
    this.cityBox = [...box];
    if(animate && this.box) this.glide(box); else { this.cancelGlide(); this.box = box; this.paintView(); }
  }
  cancelGlide(){ if(!this.goal) return; this.goal = null; this.endInteraction(); const done = this.onSettled; this.onSettled = null; done?.(); }
  glide(box, ms = GLIDE_MS){
    if(REDUCED || !this.box){ this.goal = null; this.box = box; this.paintView(); return; }
    this.goal = {from:[...this.box], to:box, t0:performance.now(), ms};
    this.beginInteraction();
    const step = t => {
      const g = this.goal; if(!g) return;
      const p = Math.min(1, (t - g.t0) / g.ms), e = 1 - Math.pow(1 - p, 3);
      this.box = g.from.map((v, i) => v + (g.to[i] - v) * e);
      this.paintView();
      if(p < 1) requestAnimationFrame(step); else { this.goal = null; this.endInteraction(); const done = this.onSettled; this.onSettled = null; done?.(); }
    };
    requestAnimationFrame(step);
  }
  paintView(){
    if(!this.svg || !this.box || this.frame) return;
    this.frame=requestAnimationFrame(()=>{this.frame=null;this.drawView();});
  }
  drawView(){
    this.svg.setAttribute('viewBox',this.box.join(' '));
    const s = this.scale(); if(!s) return;
    const zoomed = this.box[2] < this.fitBox(this.assets.viewBox)[2] / 1.9;
    this.stage.classList.toggle('zoomed', zoomed);
    this.districts.forEach(l=>{ const p = this.proj(+l.dataset.x, +l.dataset.y); l.style.transform = `translate(${p.x.toFixed(1)}px,${p.y.toFixed(1)}px) translate(-50%,-50%)`; });
    this.pips.querySelectorAll('circle').forEach(c => c.setAttribute('r', (4.5 / s).toFixed(2)));
    this.placeCard();
    this.paintBall?.();
  }
  point(e){
    const r=this.stageRect(), [x,y,w,h]=this.box;
    const scale=Math.min(r.width/w,r.height/h);
    return {x:x+(e.clientX-r.left-(r.width-w*scale)/2)/scale,y:y+(e.clientY-r.top-(r.height-h*scale)/2)/scale};
  }
  beginInteraction(){
    clearTimeout(this.idleTimer); this.stage.classList.add('interacting');
  }
  endInteraction(){
    clearTimeout(this.idleTimer);
    if(!this.dragging) this.idleTimer=setTimeout(()=>this.stage.classList.remove('interacting'),120);
  }
  zoom(factor, point){
    if(!this.box) return;
    this.cancelGlide();
    this.beginInteraction();
    const [x,y,w,h] = this.box, width = Math.min(this.assets.viewBox[2]*1.5, Math.max(35,w*factor));
    const f = width/w, p = point || {x:x+w/2,y:y+h/2};
    this.box = [p.x-(p.x-x)*f,p.y-(p.y-y)*f,width,h*f]; this.paintView();
    this.endInteraction();
  }
  wirePan(){
    const pointers = new Map(); let previous = null, origin = null, down = null, moved = false;
    const midpoint = () => {
      const pts = [...pointers.values()];
      return {clientX:pts.reduce((s,p)=>s+p.x,0)/pts.length,clientY:pts.reduce((s,p)=>s+p.y,0)/pts.length,
        distance:pts.length===2 ? Math.hypot(pts[1].x-pts[0].x,pts[1].y-pts[0].y) : 0};
    };
    this.svg.onpointerdown = e => {
      if(e.button !== 0) return;
      e.preventDefault(); this.rect=this.svg.getBoundingClientRect(); this.cancelGlide();
      this.dragging=true; this.beginInteraction();
      pointers.set(e.pointerId,{x:e.clientX,y:e.clientY});
      previous = midpoint(); down = e.target.closest('[data-location]')?.dataset.location; moved = pointers.size>1;
      origin=previous;
      this.svg.setPointerCapture(e.pointerId); this.svg.classList.add('dragging');
    };
    this.svg.onpointermove = e => {
      if(!pointers.has(e.pointerId)) return;
      pointers.set(e.pointerId,{x:e.clientX,y:e.clientY});
      const next = midpoint();
      const from = this.point(previous), to = this.point(next);
      if(Math.hypot(next.clientX-origin.clientX,next.clientY-origin.clientY)>4) moved=true;
      this.box[0] += from.x-to.x; this.box[1] += from.y-to.y;
      if(previous.distance && next.distance) this.zoom(previous.distance/next.distance,this.point(next));
      this.paintView(); previous = next;
    };
    const end = e => {
      if(!pointers.has(e.pointerId)) return;
      pointers.delete(e.pointerId);
      if(e.type==='pointerup' && !moved){ if(down) this.select(down, this.scale() < this.cityScale() * PICK_ZOOM * .9); else this.deselect(); }
      moved = true;
      if(pointers.size) previous=midpoint(); else {
        this.dragging=false; this.svg.classList.remove('dragging'); this.endInteraction();
      }
    };
    this.svg.onpointerup = end; this.svg.onpointercancel = end; this.svg.onlostpointercapture = end;
    this.stage.onselectstart = this.svg.ondragstart = e=>e.preventDefault();
    this.svg.addEventListener('wheel', e => {e.preventDefault(); this.rect=this.svg.getBoundingClientRect(); this.zoom(Math.exp(Math.max(-1,Math.min(1,e.deltaY*.002))),this.point(e));},{passive:false});
    this.svg.addEventListener('mouseover', e => { const fp = e.target.closest('[data-location]'); if(fp) this.light(fp.dataset.location, false); });
    this.svg.addEventListener('mouseout', e => { const fp = e.target.closest('[data-location]'); if(fp) this.light(null, false); });
  }
  wireBall(){
    this.ball = this.root.querySelector('.ball');
    this.shadow = this.root.querySelector('.shadow');
    if(!this.ball) return;
    this.orb = {x:880, y:542, size:170};
    this.busy = false;
    this.ball.addEventListener('click', () => {
      if(this.busy) return;
      this.squishBall(); this.ballRing();
      const r = this.ball.getBoundingClientRect();
      let orbs = 0;
      const onEach = () => {
        this.squishBall();
        this.orb.size = Math.min(230, this.orb.size * 1.08);
        this.paintBall();
        if(--orbs <= 0) this.busy = false;
      };
      orbs = window.__consumeBalls ? window.__consumeBalls(r.left + r.width/2, r.top + r.height/2, onEach) : 0;
      if(orbs > 0){ this.busy = true; return; }
      this.ball.classList.remove('spin'); void this.ball.offsetWidth; this.ball.classList.add('spin');
      if(REDUCED) return;
      for(let i = 0; i < 10; i++){
        const c = document.createElement('i'); c.className = 'coin';
        const a = Math.random() * Math.PI - Math.PI, d = 50 + Math.random() * 110;
        c.style.left = (r.left + window.scrollX + r.width/2) + 'px'; c.style.top = (r.top + window.scrollY + r.height*.4) + 'px';
        c.style.setProperty('--dx', Math.cos(a) * d + 'px'); c.style.setProperty('--dy', (Math.abs(Math.sin(a)) * d + 120) + 'px');
        c.style.animationDelay = (Math.random() * .12) + 's';
        document.body.appendChild(c); setTimeout(() => c.remove(), 1400);
      }
    });
    if(REDUCED){ this.lift = 0; return; }
    if(this.ballHover) document.removeEventListener('mousemove', this.ballHover);
    document.addEventListener('mousemove', this.ballHover = e => {
      if(this.ballLoop !== this.buildToken) return;
      const r = this.ball.getBoundingClientRect();
      const dx = e.clientX - (r.left + r.width/2), dy = e.clientY - (r.top + r.height/2), d = Math.hypot(dx, dy) || 1;
      this.ball.style.setProperty('--hx', (34 + dx/d * 20) + '%'); this.ball.style.setProperty('--hy', (32 + dy/d * 20) + '%');
    });
    this.wakeBall();
  }
  wakeBall(){
    if(!this.ball || REDUCED || this.ballLoop === this.buildToken) return;
    const token = this.ballLoop = this.buildToken;
    const loop = t => {
      if(token !== this.buildToken || !this.svg.isConnected || !this.stage.offsetParent){
        if(this.ballLoop === token) this.ballLoop = null;
        return;
      }
      if(!document.hidden){
        const px = this.orb.size * this.scale();
        this.lift = (1 + Math.sin(t/700)) * px * .012;
        this.paintBall();
      }
      requestAnimationFrame(loop);
    };
    requestAnimationFrame(loop);
  }
  squishBall(){
    [this.ball.querySelector('i'), this.ball.querySelector('u')].forEach(el => { el.classList.remove('squish'); void el.offsetWidth; el.classList.add('squish'); });
  }
  ballRing(){
    const r = this.ball.getBoundingClientRect(), i = document.createElement('i');
    i.className = 'ring';
    i.style.left = (r.left + window.scrollX) + 'px'; i.style.top = (r.top + window.scrollY) + 'px';
    i.style.width = r.width + 'px'; i.style.height = r.height + 'px';
    document.body.appendChild(i); setTimeout(() => i.remove(), 900);
  }
  paintBall(){
    if(!this.ball || !this.box) return;
    const s = this.scale(), p = this.proj(this.orb.x, this.orb.y), px = this.orb.size * s;
    const lift = this.lift || 0;
    this.ball.style.width = this.ball.style.height = px + 'px';
    this.ball.style.transform = `translate(${(p.x - px/2).toFixed(1)}px,${(p.y - px/2 - lift).toFixed(1)}px)`;
    const k = Math.max(.35, 1 - lift/(px*3));
    this.shadow.style.width = px + 'px'; this.shadow.style.height = (px*.16) + 'px';
    this.shadow.style.transform = `translate(${(p.x - px/2).toFixed(1)}px,${(p.y + px*.42).toFixed(1)}px) scale(${k.toFixed(3)})`;
    this.shadow.style.opacity = (.5*k).toFixed(2);
  }
  light(key, fromList = true){
    if(this.hot && this.paths.get(this.hot)) this.paths.get(this.hot).classList.remove('hot');
    this.hot = key;
    if(key && fromList && this.paths.get(key)) this.paths.get(key).classList.add('hot');
    if(this.list) this.list.querySelectorAll('.hot').forEach(p => p.classList.remove('hot'));
    if(key && !fromList && this.list) this.list.querySelector(`[data-pick="${CSS.escape(key)}"]`)?.classList.add('hot');
  }
  wantPlans(){
    if(this.plansAsked) return;
    this.plansAsked = true;
    loadFloorPlans().then(plans => { this.plans = plans; if(plans && this.svg) this.update(); });
  }
  planOf(b){ const code = b?.layout; return code && this.plans?.plans?.[code] ? code : null; }
  layoutTag(b){ return b?.layout ? `<span class="lp-tag">${ssEsc(b.layout)}</span>` : ''; }
  layoutKeys(cat = this.fs.cat){
    const P = premises();
    if(this.layoutKeysOf?.P !== P) this.layoutKeysOf = {P, byCat: new Map()};
    const memo = this.layoutKeysOf.byCat;
    if(!memo.has(cat)){
      const keys = new Set();
      [...(P?.buildings || []), ...(P?.forSale || [])].forEach(b => { if(b.type === cat && b.layout) keys.add(b.layout); });
      memo.set(cat, [...keys].sort((a, b) => a.localeCompare(b, 'en', {numeric: true})));
    }
    return memo.get(cat);
  }
  layoutOn(code){
    const lit = this.fs.layouts || [];
    if(!lit.length) return true;
    const keys = this.layoutKeys();
    return keys.every(c => lit.includes(c)) || lit.includes(code);
  }
  paintCardPlan(key){
    const box = this.card?.querySelector('.lp-plan'); if(!box) return;
    const b = key ? this.sites?.get(key) || premises()?.forSale.find(s => s.key === key) : null;
    if(b?.layout) this.wantPlans();
    const code = this.planOf(b);
    box.hidden = !code;
    if(!code){ box.innerHTML = ''; box.dataset.sig = ''; return; }
    if(box.dataset.sig === code && box.dataset.lang === ttLang) return;
    box.dataset.sig = code; box.dataset.lang = ttLang;
    const plan = this.plans.plans[code], wh = b.type === 'warehouse', n = wh ? plan.bays : plan.doors;
    const count = wh ? tt("map.plan.bays", {one: "{n} loading bay", other: "{n} loading bays"}, {n})
      : tt("map.plan.doors", {one: "{n} entrance", other: "{n} entrances"}, {n});
    box.innerHTML = `<div class="lp-planhead"><span class="lp-lab" tabindex="0" data-tip="${attr(floorPlanTip())}">${ssEsc(MAP_WORDS.rowLayout)}</span><b>${ssEsc(code)}</b><span class="lp-count">${ssEsc(count)}</span><span class="lp-scalehost"></span></div>`
      + `<div class="lp-planbox">${floorPlanSvg(plan, 10, tt("map.plan.aria", "Floor plan {code}", {code}))}</div>`;
  }
  sizeCardPlan(r){
    const card = this.card, box = card.querySelector('.lp-plan');
    const cs = getComputedStyle(card), px = k => parseFloat(cs[k]) || 0;
    const borderY = px('borderTopWidth') + px('borderBottomWidth'), padY = px('paddingTop') + px('paddingBottom');
    const outer = Math.max(120, r.height - 24);
    card.style.maxHeight = `${cs.boxSizing === 'border-box' ? outer : outer - borderY - padY}px`;
    if(box && !box.hidden && box.dataset.sig){
      const svg = box.querySelector('svg'), plan = this.plans.plans[box.dataset.sig];
      const others = card.scrollHeight + borderY - svg.getBoundingClientRect().height;
      box.style.setProperty('--lp-plan-max', `${Math.max(90, Math.min(160, Math.floor(outer - others)))}px`);
      const sr = svg.getBoundingClientRect(), s = Math.min(sr.width / (plan.w / FLOOR_PLAN_PX), sr.height / (plan.h / FLOOR_PLAN_PX));
      const bar = floorPlanScale(s), host = box.querySelector('.lp-scalehost');
      if(s > 0 && host.dataset.sig !== bar){ host.dataset.sig = bar; host.innerHTML = bar; }
    }
    card.classList.toggle('lp-scroll', card.scrollHeight > card.clientHeight + 1);
  }
  rows(){
    if(this.finderOn()) return this.saleView() ? this.saleRows() : this.finderRows();
    const seen = new Set(), rows = [];
    const add = r => { if(!seen.has(r.key)){ seen.add(r.key); rows.push(r); } };
    const site = b => ({key:b.key, address:b.address, hood:b.neighbourhood, business:b, region:this.assets.byKey.get(b.key)?.region, bounds:this.assets.byKey.get(b.key)?.bounds});
    const mine = [...this.businesses.values()].map(site);
    if(this.layers.mine) mine.forEach(add);
    if(this.layers.fnd) mine.filter(r => this.findings.has(r.key)).forEach(add);
    if(this.layers.own){
      mine.filter(r => this.owned.has(r.key)).forEach(add);
      for(const o of this.owned.values()) add({key:o.key, address:o.address, hood:this.assets.byKey.get(o.key)?.hood, owned:o, region:this.assets.byKey.get(o.key)?.region, bounds:this.assets.byKey.get(o.key)?.bounds});
    }
    if(this.layers.home) for(const h of this.homes.values()) add({key:h.key, address:h.address, hood:this.assets.byKey.get(h.key)?.hood, home:h, region:this.assets.byKey.get(h.key)?.region, bounds:this.assets.byKey.get(h.key)?.bounds});
    if(this.layers.all) this.assets.buildings.forEach(b => add({key:b.key, address:b.address, hood:b.hood, business:this.businesses.get(b.key), region:b.region, bounds:b.bounds}));
    const q = this.query.trim().toLowerCase();
    return q ? rows.filter(r => `${r.address} ${r.hood ? hoodName(r.hood) : ''} ${r.business?.name || ''} ${r.business?.type || ''}`.toLowerCase().includes(q)) : rows;
  }
  update(){
    if(!this.svg) return;
    this.stale = false;
    if(this.panel && this.fs.on && !odNeed("premises") && !odError("premises") && odSameScope(this.finderDrawnScope, odScope())){
      this.businesses = mapBusinesses();
      if(this.businesses.has(this.selected)){
        this.findings = mapFindings();
        this.owned = new Map((D?.ownedBuildings || []).map(b=>[b.key,b]));
        this.homes = new Map((D?.homes || []).map(h=>[h.key,h]));
        this.paths.forEach((path, key) => path.classList.toggle('sel', key === this.selected));
        this.fillCard();
      }
      return;
    }
    if(this.panel && premises() && !this.root.querySelector('.places .filters')) this.build();
    this.businesses = mapBusinesses(); this.findings = mapFindings();
    this.owned = new Map((D?.ownedBuildings || []).map(b=>[b.key,b]));
    this.homes = new Map((D?.homes || []).map(h=>[h.key,h]));
    this.sites = new Map((premises()?.buildings || []).map(b => [b.key, b]));
    this.listings = new Map((premises()?.forSale || []).map(s => [s.key, s]));
    this.counts = null;
    this.loadFinder();
    if(premises()) this.wantPlans();
    const waiting = this.panel && this.fs.on && !odNeed("premises");
    if(waiting){
      this.root.classList.add('finder'); this.citymap.classList.add('finder');
      this.stage.classList.add('finder', 'panel');
    }
    this.paintControls();
    const counts = {mine:this.businesses.size, own:this.owned.size, home:this.homes.size, fnd:[...this.businesses.keys()].filter(k => this.findings.has(k)).length, all:this.assets.buildings.length};
    this.root.querySelectorAll('.lay').forEach(chip => { chip.querySelector('.n').textContent = counts[chip.dataset.l]; });
    this.matches = this.rows();
    const keys = new Set(this.matches.map(b=>b.key));
    const searching = !this.finderOn() && !!this.query.trim();
    this.stage.classList.toggle('all', this.layers.all);
    this.paths.forEach((path,key) => {
      const business = this.businesses.has(key), owned = this.owned.has(key);
      path.classList.toggle('mine', business);
      path.classList.toggle('owned', !business && owned);
      path.classList.toggle('home', !business && this.homes.has(key));
      path.classList.toggle('cand', this.finderOn() && keys.has(key));
      path.classList.toggle('hot', searching && keys.has(key));
      path.classList.toggle('buy', this.finderOn() && !this.saleView() && keys.has(key) && this.sites.get(key)?.status === 'rival');
      path.classList.toggle('dim', !keys.has(key) && key!==this.selected);
      path.classList.toggle('sel', key===this.selected);
      path.querySelector('title').textContent=[this.businesses.get(key)?.name,this.assets.byKey.get(key).address].filter(Boolean).join(' · ');
    });
    this.pips.innerHTML = this.layers.fnd ? [...this.findings.keys()].filter(k => keys.has(k) && this.assets.byKey.get(k)?.bounds).map(k => {
      const [x,y,w,h] = this.assets.byKey.get(k).bounds;
      return `<circle class="pip ${mapKind(this.findings.get(k))}" cx="${(x+w/2).toFixed(1)}" cy="${(y+h/2).toFixed(1)}" r="4"></circle>`;
    }).join('') : '';
    const cnt = this.root.querySelector('.srch .cnt'); if(cnt) cnt.textContent = waiting ? "—" : this.matches.length;
    if(this.list && this.finderOn()){
      const focusedKey=this.list.contains(document.activeElement)?document.activeElement.dataset.pick:null, listScroll=this.list.scrollTop;
      const all = this.matches;
      const some = this.showAll ? all : all.slice(0, 80);
      this.list.innerHTML = waiting ? odWaitHtml("premises") : (this.saleView() ? this.saleList(some) : this.finderList(some))
        + (all.length > some.length ? `<button type="button" class="more" data-more aria-label="${attr(tt("map.list.more", "Show the remaining places"))}">+${all.length - some.length}</button>` : '')
        + (all.length ? '' : `<div class="empty">${ssEsc(tt("map.list.empty", "Nothing matches."))}</div>`);
      if(focusedKey) [...this.list.children].find(b=>b.dataset.pick===focusedKey)?.focus({preventScroll:true});
      this.list.scrollTop=listScroll;
    }
    this.fillCard(); this.paintView();
    this.finderDrawnScope = premises() && this.finderOn() ? odBoardScope || odScope() : null;
  }
  fillCard(){
    const card = this.card; if(!card) return;
    const key = this.selected, b = this.businesses.get(key), loc = this.assets.byKey.get(key), owned = this.owned.get(key), home = this.homes.get(key);
    const focusGrow = !!document.activeElement?.classList?.contains('mf-grow') && card.contains(document.activeElement);
    if(!key){ card.hidden = true; card.classList.remove('in'); this.paintFacts(null); this.paintCardPlan(null); return; }
    const trading = b && b.status !== 'vacant';
    const title = owned && (!b || b.status === 'vacant') ? owned.address : b?.name || home?.address || loc?.address || owned?.address || tt("map.card.unavailable", "Location unavailable");
    const siteAddr = (b || home) && !this.planning && typeof siteHref === 'function' ? siteHref(key) : '';
    const shown = ssEsc(title.replace(/^\[\w+\]\s*/, ''));
    card.querySelector('h3').innerHTML = siteAddr ? `<a class="ss-sl" href="${attr(siteAddr)}" data-tip="${attr(tt("map.site.open", "Open its page"))}">${shown}</a>` : shown;
    const sub = b ? `${ssEsc(b.address)} · ${ssEsc(b.type)}`
      : owned ? ssEsc(owned.purchaseDay != null ? tt("map.card.owned.day", "Owned building · bought day {d}", {d: owned.purchaseDay}) : tt("map.card.owned", "Owned building"))
      : home ? ssEsc(tt("map.card.home", "Home")) + (loc?.hood ? ` · ${ssEsc(hoodName(loc.hood))}` : '')
      : ssEsc((loc?.hood && hoodName(loc.hood)) || loc?.address || '');
    card.querySelector('.sub').innerHTML = `<span class="hood"${hoodColorAttr(loc?.hood || b?.neighbourhood)}>${ssEsc(hoodCode(b, loc?.hood || b?.neighbourhood))}</span><span>${sub}${!loc ? ` · ${ssEsc(tt("map.card.nopos", "no map position"))}` : ''}</span>`;
    const stat = (v, lab) => `<div class="num"><b class="mono">${v}</b><span>${ssEsc(lab)}</span></div>`;
    const perDay = tt("map.stat.rent", "rent / day");
    card.querySelector('.nums').innerHTML = trading
      ? stat(`<span class="${(b.profit || 0) >= 0 ? 'pos' : 'neg'}">${ssEsc(fmt(b.profit || 0))}</span>`, tt("map.stat.yesterday", "yesterday")) + stat(ssEsc(fmt(b.rent || 0)), perDay) + stat(ssEsc(b.staff ?? '—'), tt("map.stat.staff", "staff"))
      : b ? stat(ssEsc(fmt(b.rent || 0)), perDay) + stat('—', tt("map.stat.closed", "not trading"))
      : owned ? stat(owned.purchasePrice != null ? ssEsc(money(owned.purchasePrice)) : '—', tt("map.stat.paid", "paid"))
      : home ? stat(ssEsc(fmt(home.rent || 0)), perDay) : '';
    const findings = this.findings.get(key) || [];
    const f = card.querySelector('.finds2');
    f.innerHTML = findings.map(a => `<div class="f ${mapKind([a])}"><i></i><span>${ssEsc(splitFinding(a).what)}<span class="fa">${findingAmount(a)}</span></span></div>`).join('');
    f.hidden = !findings.length;
    const go = card.querySelector('.go2');
    go.hidden = (!b && !home) || !!this.planning;
    go.setAttribute('href', siteAddr || '#detail');
    this.paintPlanGo(key);
    this.paintFacts(key, focusGrow);
    this.paintCardPlan(key);
    if(card.classList.contains('in')) this.placeCard();
  }
  paintPlanGo(key){
    const go = this.card.querySelector('.fplan-go'); if(!go) return;
    const b = this.planning && key ? this.sites?.get(key) : null, store = b && this.businesses?.get(key);
    const yours = b && b.status === 'mine' && (!b.occupant || (b.occupant.typeSlug === this.fs.type && store && !store.hasTraded));
    go.hidden = !(b && b.type === this.fs.cat && (this.candidate(b) || yours));
    if(go.hidden) return;
    go.textContent = this.planning.label?.() || tt("map.fplan.go", "Plan here");
  }
  showCard(){
    const card = this.card; if(!card || !this.selected) return;
    card.hidden = false; this.placeCard(); card.classList.add('in');
  }
  placeCard(){
    const card = this.card; if(!card || card.hidden || !this.selected) return;
    const loc = this.assets.byKey.get(this.selected), r = this.stageRect();
    this.sizeCardPlan(r);
    if(!loc?.bounds){
      card.classList.remove('flip'); card.style.removeProperty('--tail-y'); card.style.transform = 'translate(16px,16px)'; return;
    }
    const [x,y,w,h] = loc.bounds, p = this.proj(x + w/2, y + h/2), lo = this.proj(x, y), hi = this.proj(x + w, y + h);
    const limit = r.width - (this.hasPanel() ? this.panelWidth() + 14 : 16);
    const flip = hi.x + CARD_GAP + card.offsetWidth > limit;
    card.classList.toggle('flip', flip);
    const cw = card.offsetWidth, ch = card.offsetHeight;
    let left = flip ? lo.x - CARD_GAP - cw : hi.x + CARD_GAP;
    left = Math.max(12, Math.min(limit - cw, left));
    let top = Math.max(12, Math.min(r.height - ch - 12, p.y - 34));
    const z = this.root.querySelector('.zoomer');
    if(z){
      const zr = z.getBoundingClientRect(), sr = this.stageRect();
      const zl = zr.left - sr.left - 8, zt = zr.top - sr.top - 8, zrgt = zr.right - sr.left + 8, zb = zr.bottom - sr.top + 8;
      if(left < zrgt && left + cw > zl && top < zb && top + ch > zt){
        if(zl - cw >= 12) left = zl - cw; else top = Math.max(12, zt - ch);
      }
    }
    card.style.transform = `translate(${left.toFixed(1)}px,${top.toFixed(1)}px)`;
    card.style.setProperty('--tail-y', `${Math.max(10, Math.min(ch - 22, p.y - top - 6)).toFixed(1)}px`);
  }
  async select(key, focus=true, fresh=false){
    if(this.finderOn() && !premises() && !mapBusinesses().has(key)) return;
    this.selected=key;this.freshSelection=fresh;
    finderPickRemember(this);
    if(!await this.ready) return;
    if(this.selected!==key) return;
    if(this.finderOn() && !premises() && !mapBusinesses().has(key)) return;
    this.rect = null;
    if(!this.stageRect().width){ this.rect = null; requestAnimationFrame(() => { if(this.selected === key) this.select(key, focus, fresh); }); return; }
    if(fresh){
      this.query = ''; if(this.search) this.search.value = '';
    }
    const b=this.assets.byKey.get(key);
    this.card?.classList.remove('in');
    if(b?.bounds && focus){
      const r = this.stageRect(), [x,y,w,h]=b.bounds, cx = x+w/2, cy = y+h/2;
      const s = Math.max(this.scale(), this.cityScale() * PICK_ZOOM);
      const free = this.freeWidth(), cw = (this.card && parseFloat(getComputedStyle(this.card).width)) || 290;
      const zw = (this.root.querySelector('.zoomer')?.offsetWidth || 0) + 32;
      const at = Math.max(24, Math.min(free*.44, free - zw - cw - CARD_GAP - (w*s)/2));
      const box = [cx - at/s, cy - (r.height/2)/s, r.width/s, r.height/s];
      this.cancelGlide();
      this.onSettled = () => { if(this.selected === key) this.showCard(); };
      this.update();
      this.glide(box);
      if(!this.goal){ const done = this.onSettled; this.onSettled = null; done?.(); }
    } else {
      this.update();
      this.showCard();
    }
  }
  deselect(){
    if(!this.selected) return;
    this.selected = null; this.onSettled = null;
    finderPickRemember(this);
    if(this.card){ this.card.hidden = true; this.card.classList.remove('in'); }
    this.paths?.forEach(path => path.classList.remove('sel'));
    this.update();
  }
  drop(){
    if(mapLayoutView === this) mapLayoutUi?.close(false);
    mapViews.delete(this);
    this.resizeObserver?.disconnect();
    if(this.ballHover) document.removeEventListener('mousemove', this.ballHover);
    this.buildToken++;
  }
  resetCharacter(){
    if(mapLayoutView === this) mapLayoutUi?.close(false);
    const finding = this.fs.on && !premises() && odOnDemand();
    this.selected=null; this.query=''; this.hot=null; this.onSettled=null;
    this.fsCharacter = undefined; this.showAll = false;
    this.fs = this.planning ? this.planState(this.planning.preset) : finderDefaults();
    this.loadFinder();
    if(!this.planning) this.fs.on = finding;
    this.savedUsed = null; this.closeNaming();
    if(this.orb) this.orb.size = 170;
    if(this.svg){ if(this.search) this.search.value=''; this.layers = {mine:true, own:true, home:true, fnd:true, all:false};
      this.root.querySelectorAll('.lay').forEach(c => { c.classList.toggle('off', !this.layers[c.dataset.l]); c.setAttribute('aria-pressed', String(this.layers[c.dataset.l])); });
      this.reset(); this.update(); }
  }
}
const sfProject = (pt, regions) => typeof StreetFoodModel === "object" && StreetFoodModel && pt
  && Number.isFinite(pt.x) && Number.isFinite(pt.z) ? StreetFoodModel.project({x: pt.x, z: pt.z}, regions) : null;
class StreetFoodMapView extends CityMapView {
  constructor(root, options = {}){
    super(root, {panel: false});
    this.sf = options;
    this.state = null;
    this.pinEls = [];
    root.classList.add('sf-city');
  }
  build(){
    const a = this.assets, id = this.root.id, clipId = `${id}-clip`;
    this.root.innerHTML = `<div class="citymap sf-citymap${this.narrow ? " narrow" : ""}"><div class="stage" data-stage>
      <svg class="map-canvas" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="${attr(tt("map.sf.map.canvas", "City map with Street Food places and the plan's stops"))}">
      <defs><clipPath id="${clipId}"><rect class="map-region-clip" x="0" y="0" width="${a.viewBox[2]}" height="${a.viewBox[3]}"/></clipPath></defs><g clip-path="url(#${clipId})"><image class="map-detail-background" x="0" y="0" width="${a.viewBox[2]}" height="${a.viewBox[3]}" href="${a.imageUrl}"/><image class="map-fast-background" x="0" y="0" width="${a.viewBox[2]}" height="${a.viewBox[3]}" href="${a.previewUrl}"/>
      <g class="map-footprints">${a.buildings.map(b => `<path class="location fp" data-location="${ssEsc(b.key)}" d="${b.path}" fill-rule="evenodd"><title>${ssEsc(b.address)}</title></path>`).join('')}</g>
      <g class="sf-marks"></g><g class="sf-spots"></g><g class="map-pips"></g></g></svg>
      <div class="layer">${(a.districtLabels || []).map(l=>`<span class="dlabel" data-x="${l.anchor[0]}" data-y="${l.anchor[1]}">${ssEsc(l.label)}</span>`).join('')}<div class="sf-pins"></div></div>
      <div class="zoomer" role="group" aria-label="${attr(MAP_WORDS.zoom)}" data-mw-aria="zoom"><button type="button" class="ibtn" data-action="in" aria-label="${attr(MAP_WORDS.zoomIn)}" data-mw-aria="zoomIn">+</button><button type="button" class="ibtn" data-action="out" aria-label="${attr(MAP_WORDS.zoomOut)}" data-mw-aria="zoomOut">−</button><button type="button" class="ibtn" data-action="reset" aria-label="${attr(MAP_WORDS.city)}" data-mw-aria="city" data-tip="${attr(MAP_WORDS.city)}" data-mw-tip="city">${ICON.home}</button></div>
    </div></div>`;
    this.svg = this.root.querySelector('.map-canvas');
    this.stage = this.root.querySelector('[data-stage]');
    this.citymap = this.root.querySelector('.citymap');
    this.layer = this.root.querySelector('.layer');
    this.card = null; this.search = null; this.list = null;
    this.paths = new Map([...this.root.querySelectorAll('[data-location]')].map(p => [p.dataset.location, p]));
    this.pips = this.root.querySelector('.map-pips');
    this.marks = this.root.querySelector('.sf-marks');
    this.spotLayer = this.root.querySelector('.sf-spots');
    this.spotBase = null; this.spotEls = new Map();
    this.pinHost = this.root.querySelector('.sf-pins');
    this.districts = [...this.root.querySelectorAll('.dlabel')];
    this.buildToken++;
    this.wirePan();
    this.svg.addEventListener('pointerdown', e => { this.sfDown = {clientX: e.clientX, clientY: e.clientY,
      spot: e.target.closest?.('[data-spot]')?.dataset.spot || null}; });
    this.resizeObserver?.disconnect();
    this.resizeObserver = new ResizeObserver(() => {this.rect=null; this.refit(); this.paintView();});
    this.resizeObserver.observe(this.svg);
    this.reset();
    if(typeof wireTips === "function") wireTips();
    this.sf.onReady?.();
  }
  show(state){ this.state = state; if(this.svg) this.update(); }
  toMap(pt){ return sfProject(pt, this.assets?.regions || []); }
  update(){
    if(!this.svg || !this.state) return;
    this.stale = false;
    const st = this.state;
    this.paths.forEach((path, key) => {
      const lay = st.layerOf.get(key) || '';
      if((path.dataset.sf || '') !== lay){ if(lay) path.dataset.sf = lay; else delete path.dataset.sf; }
      const open = lay ? st.open.get(key) : undefined;
      path.classList.toggle('sf-src', !!lay);
      path.classList.toggle('sf-shut', !!lay && open === false);
      path.classList.toggle('sf-unk', !!lay && open == null);
      path.classList.toggle('sf-stop', st.stopKeys.has(key));
      path.classList.toggle('sel', key === st.pickKey);
    });
    const marks = [], pins = [];
    this.paintSpots(st);
    st.points.forEach(o => {
      const p = this.toMap(o); if(!p) return;
      const cls = `sf-pt${o.open === false ? ' sf-shut' : o.open == null ? ' sf-unk' : ''}${o.key === st.pickKey ? ' sel' : ''}`;
      marks.push(o.layer === 'commissary'
        ? `<rect class="${cls} sf-com" data-r="5" data-x="${p.x.toFixed(2)}" data-y="${p.y.toFixed(2)}" data-sf="${o.layer}"><title>${ssEsc(o.name || o.address || '')}</title></rect>`
        : `<circle class="${cls}" data-r="4" cx="${p.x.toFixed(2)}" cy="${p.y.toFixed(2)}" data-sf="${o.layer}"><title>${ssEsc(o.name || o.address || '')}</title></circle>`);
    });
    const at = st.pickPoint ? this.toMap(st.pickPoint) : null;
    if(at){
      const edge = this.toMap({x: st.pickPoint.x + st.radius, z: st.pickPoint.z});
      const r = edge ? Math.hypot(edge.x - at.x, edge.y - at.y) : 0;
      if(r > 0) marks.push(`<circle class="sf-ring" cx="${at.x.toFixed(2)}" cy="${at.y.toFixed(2)}" r="${r.toFixed(2)}"></circle>`);
      if(!st.pickKey) pins.push({cls: st.pickSpot ? 'sf-spotsel' : 'sf-spot', x: at.x, y: at.y, html: ''});
    }
    const run = [];
    const lines = [];
    st.stops.forEach((s, i) => {
      const p = this.toMap(s);
      if(!p){ if(run.length > 1) lines.push(run.slice()); run.length = 0; return; }
      run.push(p);
      pins.push({cls: `sf-stopn${s.issue ? ' bad' : ''}${s.id === st.litStop ? ' lit' : ''}`, x: p.x, y: p.y, html: String(i + 1),
        label: tt("map.sf.map.stop", "Stop {n}: {name}", {n: i + 1, name: s.name || ''})});
    });
    if(run.length > 1) lines.push(run);
    lines.forEach(l => marks.push(`<polyline class="sf-route" points="${l.map(p => `${p.x.toFixed(2)},${p.y.toFixed(2)}`).join(' ')}"></polyline>`));
    st.vehicles.forEach(v => {
      const p = this.toMap(v.position); if(!p) return;
      pins.push({cls: `sf-veh ${v.kind === 'truck' ? 'truck' : 'cart'}`, x: p.x, y: p.y, html: `<svg viewBox="0 0 24 24" aria-hidden="true">${PATHS.truck}</svg>`, label: v.name || ''});
    });
    this.marks.innerHTML = marks.join('');
    this.marks.querySelectorAll('rect[data-x]').forEach(r => { r.setAttribute('x', r.dataset.x); r.setAttribute('y', r.dataset.y); });
    this.pinHost.innerHTML = pins.map(p => `<span class="sf-pin ${p.cls}"${p.label ? ` title="${attr(p.label)}"` : ''}>${p.html}</span>`).join('');
    this.pinEls = [...this.pinHost.children].map((el, i) => [el, pins[i].x, pins[i].y]);
    this.paintView();
  }
  paintSpots(st){
    if(st.spotBase !== this.spotBase){
      this.spotBase = st.spotBase;
      const kind = st.spotKind === 'truck' ? 'truck' : 'cart', word = st.spotWord || '';
      this.spotLayer.innerHTML = (st.spotBase || []).map(x => {
        const p = this.toMap(x);
        return p ? `<circle class="sf-sp ${kind}" data-spot="${attr(x.id)}" data-r="3" cx="${p.x.toFixed(2)}" cy="${p.y.toFixed(2)}"><title>${ssEsc(word)}</title></circle>` : '';
      }).join('');
      this.spotEls = new Map([...this.spotLayer.querySelectorAll('[data-spot]')].map(c => [c.dataset.spot, c]));
      this.spotLit = new Set();
      this.drawSpotSizes();
    }
    const lit = new Set([...(st.spotNear || []), ...(st.spotSel ? [st.spotSel] : [])]);
    (this.spotLit || new Set()).forEach(id => { if(!lit.has(id)) this.spotEls.get(id)?.classList.remove('near', 'sel'); });
    lit.forEach(id => { const c = this.spotEls.get(id); if(!c) return; c.classList.toggle('sel', id === st.spotSel); c.classList.toggle('near', id !== st.spotSel); });
    this.spotLit = lit;
  }
  drawSpotSizes(){
    const s = this.scale(); if(!s || !this.spotLayer) return;
    const r = (3 / s).toFixed(2);
    this.spotEls.forEach(c => c.setAttribute('r', r));
  }
  drawView(){
    super.drawView();
    const s = this.scale(); if(!s) return;
    this.drawSpotSizes();
    this.marks.querySelectorAll('[data-r]').forEach(c => {
      const r = +c.dataset.r / s;
      if(c.tagName.toLowerCase() === 'rect'){
        c.setAttribute('width', (2*r).toFixed(2)); c.setAttribute('height', (2*r).toFixed(2));
        c.setAttribute('x', (+c.dataset.x - r).toFixed(2)); c.setAttribute('y', (+c.dataset.y - r).toFixed(2));
      } else c.setAttribute('r', r.toFixed(2));
    });
    this.pinEls.forEach(([el, x, y]) => { const p = this.proj(x, y); el.style.transform = `translate(${p.x.toFixed(1)}px,${p.y.toFixed(1)}px) translate(-50%,-50%)`; });
  }
  paintBall(){}
  wakeBall(){}
  select(key){ if(key) this.sf.onPick?.({key}); }
  deselect(){
    const d = this.sfDown; this.sfDown = null;
    if(d && d.spot){ this.sf.onPick?.({spot: d.spot}); return; }
    if(!d || !this.svg || !this.box || typeof StreetFoodModel !== "object" || !StreetFoodModel) return;
    const w = StreetFoodModel.unproject(this.point(d), this.assets.regions || []);
    if(w && Number.isFinite(w.x) && Number.isFinite(w.z)) this.sf.onPick?.({x: w.x, z: w.z});
  }
  focusOn(pt){
    const p = this.toMap(pt); if(!p || !this.box) return;
    const r = this.stageRect(), s = Math.max(this.scale(), this.cityScale() * PICK_ZOOM);
    this.cancelGlide();
    this.glide([p.x - (r.width/2)/s, p.y - (r.height/2)/s, r.width/s, r.height/s]);
  }
  fitTo(pts, tries = 30){
    const ps = (pts || []).map(p => this.toMap(p)).filter(Boolean);
    if(!ps.length || !this.assets) return;
    this.rect = null;
    if(!this.stageRect().width){ if(tries > 0) requestAnimationFrame(() => this.fitTo(pts, tries - 1)); return; }
    const xs = ps.map(p => p.x), ys = ps.map(p => p.y), pad = 60;
    const x0 = Math.min(...xs) - pad, y0 = Math.min(...ys) - pad;
    this.cancelGlide();
    this.box = this.fitBox([x0, y0, Math.max(60, Math.max(...xs) + pad - x0), Math.max(60, Math.max(...ys) + pad - y0)]);
    this.paintView();
  }
  resetCharacter(){ this.state = null; this.sfDown = null; this.fitted = false; this.spotBase = null; if(this.spotLayer) this.spotLayer.innerHTML = ''; if(this.svg){ this.marks.innerHTML = ''; this.pinHost.innerHTML = ''; this.pinEls = []; this.reset(); } }
}
function showCityMap(){
  if(!cityMapPage){ cityMapPage=new CityMapView($('cityMapPage')); return; }
  if(cityMapPage.stale) cityMapPage.update();
  cityMapPage.paintView();
  cityMapPage.wakeBall();
}
function openFinder(preset = {}, focus = false){
  if(!premises() && !odOnDemand()) return;
  if(typeof routeNext !== "undefined" && routeNext === null) routeNext = "expansion/finder";
  showPage("map");
  showCityMap();
  const view = cityMapPage;
  view.finderRestore = null;
  const toTop = () => view.root.querySelectorAll('.places, .places .list').forEach(el => { el.scrollTop = 0; });
  if(focus) toTop();
  view.setFinder(preset);
  finderPickRestore(view, false);
  if(focus) view.ready.then(ok => {
    if(!ok || page !== "map") return;
    toTop();
    const to = view.root.querySelector('.place.fr') || view.root.querySelector('[data-f="tog"]');
    if(!to) return;
    to.focus({preventScroll: true});
    const r = to.getBoundingClientRect();
    if(view.narrow || r.bottom > (window.innerHeight || 0) || r.top < 0) to.scrollIntoView({block: "nearest"});
  });
}
function showFinder(mode = "push"){
  if(!premises() && !odOnDemand()) return;
  if(typeof routeNext !== "undefined" && routeNext === null) routeNext = "expansion/finder";
  showPage("map");
  showCityMap();
  const view = cityMapPage;
  if(!view.fs.on){
    view.loadFinder();
    view.fs.on = true;
    view.ready.then(ok => { if(ok) view.update(); });
  }
  const kept = mode !== "push" ? finderEntryState() : null;
  if(mode === "push"){ finderStateRemember(view); finderPickRemember(view); }
  finderPickRestore(view, mode !== "push", kept);
}
function finderStateRemember(view){
  if(view !== cityMapPage || typeof page === "undefined" || page !== "map" || !view.finderOn()) return;
  try{
    const st = Object.assign({}, history.state || {});
    st.nxFs = finderPick(view.fs);
    history.replaceState(st, '', location.href);
  }catch(e){}
  if(typeof drawFinderCtx === "function") drawFinderCtx();
}
const finderEntryState = () => { try{ const s = (history.state || {}).nxFs; return s && typeof s === "object" ? s : null; }catch(e){ return null; } };
function finderPickRemember(view){
  if(view !== cityMapPage) return;
  try{
    const st = Object.assign({}, history.state || {});
    if(view.selected && view.finderOn()) st.nxPick = view.selected; else delete st.nxPick;
    if((history.state || {}).nxPick === st.nxPick) return;
    history.replaceState(Object.keys(st).length ? st : null, '', location.href);
  }catch(e){}
}
const finderEntryPick = () => { try{ return (history.state || {}).nxPick || null; }catch(e){ return null; } };
function finderPickRestore(view, replay, kept = null){
  const entry = location.hash, key = finderEntryPick();
  const restore = view.finderRestore = {};
  const scope = odBoardScope || odScope();
  const apply = () => view.ready.then(ok => {
    if(!ok || view.finderRestore !== restore || !odSameScope(scope, odScope())
       || page !== "map" || route !== "expansion/finder" || !view.finderOn() || location.hash !== entry) return;
    if(!odReady("premises")) return odThen("premises", apply, "finder-restore", true);
    if(kept){
      view.fs = {...view.fs, ...view.savedFilters({filters: kept}), on: true};
      view.clampSort(); view.showAll = false;
      view.update();
    }
    if(!replay){ view.saveFinder(); finderPickRemember(view); return; }
    if(key === view.selected) return;
    if(key && view.rows().some(r => r.key === key)){ view.select(key, false); return; }
    if(view.selected) view.deselect();
    else finderPickRemember(view);
  });
  odThen("premises", apply, "finder-restore", true);
}
function refreshCityMaps(){
  const character=D?.meta?.character || D?.supply?.factories?.character || D?.meta?.save;
  if(cityMapCharacter !== undefined && character!==cityMapCharacter){
    if($('locationMapDialog').open) $('locationMapDialog').close();
    mapViews.forEach(view=>view.resetCharacter());
  }
  cityMapCharacter=character;
  mapViews.forEach(view=>{
    if(view.planning && !view.root.isConnected){ view.drop(); return; }
    if(view.root.getClientRects().length) view.update(); else view.stale = true;
  });
}
function openLocationMap(key, trigger){
  const dialog=$('locationMapDialog');
  if(!dialog.open){
    dialog._returnFocus=trigger || document.activeElement;
    dialog.showModal();document.body.classList.add('map-modal-open');
  }
  const b = mapBusinesses().get(key);
  const title = $('locationMapTitle');
  if(title){
    const address = b?.address || (D?.ownedBuildings || []).find(o => o.key === key)?.address
      || (D?.homes || []).find(h => h.key === key)?.address || '';
    title.textContent = b ? `${b.name.replace(/^\[\w+\]\s*/, '')} · ${address}` : address || tt("map.dialog.title", "Location map");
  }
  if(!cityMapOverlay) cityMapOverlay=new CityMapView($('cityMapOverlay'), {panel:false});
  cityMapOverlay.select(key,true,true);
  cityMapOverlay.wakeBall();
}
document.addEventListener('click', e=>{
  const button=e.target.closest('[data-map-key]');
  if(!button) return;
  e.preventDefault();e.stopImmediatePropagation();openLocationMap(button.dataset.mapKey,button);
},true);
const locationMapDialog=$('locationMapDialog');
$('closeLocationMap').onclick=()=>locationMapDialog.close();
locationMapDialog.addEventListener('close',()=>{
  document.body.classList.remove('map-modal-open');
  const trigger=locationMapDialog._returnFocus;
  if(trigger?.isConnected) trigger.focus({preventScroll:true});
});
locationMapDialog.addEventListener('click',e=>{if(e.target===locationMapDialog){const r=locationMapDialog.getBoundingClientRect();if(e.clientX<r.left||e.clientX>r.right||e.clientY<r.top||e.clientY>r.bottom)locationMapDialog.close();}});
