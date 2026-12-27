use serde_json::{Map, Value as JsonValue};

use crate::companion::{
    MAX_INT, MAX_ROWS, ValidatorFn, boolean, bounded, integer, json_strict_int, rows, text,
};

enum Shape {
    Obj(&'static [(&'static str, Shape)]),
    Nullable(&'static Shape),
    EnumStr(&'static [&'static str]),
    EnumInt(&'static [i64]),
    Array(&'static Shape),
    Int,
    Uint,
    Bool,
    Text,
    Decimal,
}

const S_INT: Shape = Shape::Int;
const S_TEXT: Shape = Shape::Text;
const S_DECIMAL: Shape = Shape::Decimal;

const S_ADDRESS: Shape = Shape::Obj(&[("street", Shape::Text), ("number", Shape::Uint)]);

const S_UTIL_TYPE_KIND: Shape = Shape::Obj(&[("typeId", Shape::Text), ("kind", Shape::Int)]);
const S_UTIL_ACCOUNT: Shape = Shape::Obj(&[
    ("address", S_ADDRESS),
    ("service", Shape::EnumStr(&["power", "water", "internet"])),
    (
        "state",
        Shape::EnumStr(&["pending", "active", "temporary", "cut", "closed"]),
    ),
    ("owned", Shape::Bool),
    ("accruedCents", Shape::Int),
    ("fromDay", Shape::Int),
    ("lastDay", Shape::Int),
    ("owedCents", Shape::Int),
    ("dueDay", Shape::Int),
    ("lastBillCents", Shape::Int),
    ("lastBillDay", Shape::Int),
    ("depositCents", Shape::Int),
    ("connectDay", Shape::Int),
    ("temporaryUntilDay", Shape::Int),
    ("provider", Shape::Int),
    ("plan", Shape::Int),
    ("contractUntilDay", Shape::Int),
    ("monthCents", Shape::Int),
    ("outageFromHour", Shape::Int),
    ("outageUntilHour", Shape::Int),
    ("businessPlan", Shape::Bool),
]);
const S_UTIL_PLAN: Shape = Shape::Obj(&[
    ("plan", Shape::Int),
    ("mbps", Shape::Int),
    ("businessContractMonthCents", Shape::Int),
    ("businessMonthlyMonthCents", Shape::Int),
]);
const S_UTIL_PROVIDER: Shape = Shape::Obj(&[
    ("provider", Shape::Int),
    ("id", Shape::Text),
    ("districts", Shape::Array(&S_TEXT)),
    ("plans", Shape::Array(&S_UTIL_PLAN)),
]);
const S_UTILITIES: Shape = Shape::Obj(&[
    ("model", Shape::EnumStr(&["rlo-utilities-v1"])),
    (
        "terms",
        Shape::Obj(&[
            ("accrualBasis", Shape::EnumStr(&["daily-cents"])),
            ("boughtStartup", Shape::EnumStr(&["temporary-then-apply"])),
            ("closedShareThousandths", Shape::Int),
            ("connectDays", Shape::Int),
            ("dailyCapCents", Shape::Int),
            ("depositBackBills", Shape::Int),
            ("depositMonthsByGrade", Shape::Array(&S_INT)),
            ("extraPersonShareThousandths", Shape::Int),
            ("homePowerBase", Shape::Int),
            ("homePowerPerSqm", Shape::Int),
            ("homeWaterPerPerson", Shape::Int),
            ("moneyRounding", Shape::EnumStr(&["cents-half-up-to-whole"])),
            ("monthDays", Shape::Int),
            ("powerPerSqm", Shape::Array(&S_INT)),
            ("powerSeasonThousandths", Shape::Array(&S_INT)),
            ("priceLevel", Shape::Int),
            ("priceLevelMax", Shape::Int),
            ("priceLevelMin", Shape::Int),
            ("rentedStartup", Shape::EnumStr(&["active-no-deposit"])),
            ("seasonByDayOfYear", Shape::Array(&S_INT)),
            ("standingCents", Shape::Array(&S_INT)),
            ("temporaryDays", Shape::Int),
            ("temporarySurchargeThousandths", Shape::Int),
            ("unitCents", Shape::Array(&S_INT)),
            ("waterPerSqm", Shape::Array(&S_INT)),
            ("waterSeasonThousandths", Shape::Array(&S_INT)),
            ("yearDays", Shape::Int),
        ]),
    ),
    ("typeKinds", Shape::Array(&S_UTIL_TYPE_KIND)),
    ("accounts", Shape::Array(&S_UTIL_ACCOUNT)),
    ("unresolvedAccountServices", Shape::Array(&S_TEXT)),
    (
        "internet",
        Shape::Obj(&[
            ("providers", Shape::Array(&S_UTIL_PROVIDER)),
            ("installDays", Shape::Int),
            ("installFeeCents", Shape::Int),
            ("contractInstallFeeCents", Shape::Int),
            ("contractDays", Shape::Int),
            ("needs", Shape::Array(&S_TEXT)),
            (
                "futureOutageAssumption",
                Shape::EnumStr(&["no-outage-days"]),
            ),
            ("dailyRounding", Shape::Text),
            ("accrualIncludesOtherProviderSeatCharges", Shape::Bool),
        ]),
    ),
    ("internetEnabled", Shape::Bool),
    ("graceUntilDay", Shape::Int),
    ("graceAddresses", Shape::Array(&S_ADDRESS)),
    ("closureConditions", Shape::Array(&S_TEXT)),
]);

const S_PRICE_ITEM: Shape = Shape::Obj(&[
    ("itemId", Shape::Text),
    ("ownAmount", Shape::Decimal),
    ("effectiveAmount", Shape::Decimal),
    ("kind", Shape::Int),
    ("factorThousandths", Shape::Int),
    ("exchangeFactor", Shape::Nullable(&S_DECIMAL)),
    (
        "provenance",
        Shape::EnumStr(&["material-exchange", "city-kind", "registered-current"]),
    ),
    ("defaultMarketAmount", Shape::Decimal),
]);
const S_DEP_ADJ: Shape = Shape::EnumStr(&["none", "rentCostFactor"]);
const S_PRICES: Shape = Shape::Obj(&[
    ("model", Shape::EnumStr(&["rlo-prices-v1"])),
    (
        "wholesaleBasis",
        Shape::EnumStr(&["item-field-before-market-index-and-multiplier"]),
    ),
    (
        "defaultMarketBasis",
        Shape::EnumStr(&["item-field-before-market-index-and-multiplier"]),
    ),
    (
        "defaultMarketSource",
        Shape::EnumStr(&["live-registered-item"]),
    ),
    ("levelThousandths", Shape::Int),
    ("quietBand", Shape::Int),
    ("adjustmentQuiet", Shape::Int),
    ("costFactorThousandths", Shape::Int),
    ("takingsFactorThousandths", Shape::Int),
    ("items", Shape::Array(&S_PRICE_ITEM)),
    ("livingTransactionTypes", Shape::Array(&S_TEXT)),
    ("livingExcludesWholesalePurchases", Shape::Bool),
    ("adjustmentRounding", Shape::Text),
    ("statementAdjustment", Shape::EnumStr(&["already-included"])),
    ("depositAdjustment", Shape::Nullable(&S_DEP_ADJ)),
    ("depositAdjustmentBasis", Shape::Text),
    ("depositRefundAdjustment", Shape::EnumStr(&["none"])),
    ("carriedDebtInSiteForecast", Shape::Bool),
]);

const S_COMPANY_RAISE: Shape = Shape::Obj(&[
    ("employeeId", Shape::Text),
    ("raiseHourlyCents", Shape::Int),
]);
const S_COMPANY_QUOTE: Shape = Shape::Obj(&[
    ("insurer", Shape::Int),
    ("eligible", Shape::Bool),
    ("dayCents", Shape::Uint),
]);
const S_COMPANY_COVER: Shape = Shape::Obj(&[
    ("kind", Shape::Int),
    ("insurer", Shape::Int),
    ("dailyCents", Shape::Int),
    ("fromDay", Shape::Int),
    ("untilDay", Shape::Int),
    ("claims", Shape::Int),
    ("active", Shape::Bool),
    (
        "quoteInputs",
        Shape::Obj(&[
            ("averageTakingsCents", Shape::Int),
            ("income", Shape::Int),
            ("index", Shape::Int),
            ("carriedClaims", Shape::Int),
        ]),
    ),
    ("quotes", Shape::Array(&S_COMPANY_QUOTE)),
]);
const S_COMPANY_LICENCE: Shape = Shape::Obj(&[
    ("kind", Shape::Int),
    ("untilDay", Shape::Int),
    ("valid", Shape::Bool),
    ("autoRenew", Shape::Bool),
]);
const S_COMPANY_SITE: Shape = Shape::Obj(&[
    ("address", S_ADDRESS),
    ("raises", Shape::Array(&S_COMPANY_RAISE)),
    ("sickPayPolicy", Shape::Int),
    ("managerDailyAllowanceCents", Shape::Uint),
    (
        "overtime",
        Shape::Obj(&[
            ("active", Shape::Bool),
            ("fromDay", Shape::Int),
            ("untilDay", Shape::Int),
            ("dailyCents", Shape::Int),
        ]),
    ),
    ("cover", Shape::Array(&S_COMPANY_COVER)),
    ("licences", Shape::Array(&S_COMPANY_LICENCE)),
    ("hiddenCashShareThousandths", Shape::Int),
    (
        "campaign",
        Shape::Obj(&[
            ("kind", Shape::Int),
            ("active", Shape::Bool),
            ("fromDay", Shape::Int),
            ("untilDay", Shape::Int),
            ("paidCents", Shape::Int),
            ("percent", Shape::Int),
            ("discountGivenCents", Shape::Int),
        ]),
    ),
]);
const S_COMPANY_INCLUSION: Shape = Shape::Obj(&[
    ("costKind", Shape::Int),
    (
        "costName",
        Shape::EnumStr(&["wages", "premiums", "marketing", "licences", "accountant"]),
    ),
    ("statementCategory", Shape::Nullable(&S_TEXT)),
]);
const S_PART_STATE: Shape = Shape::EnumStr(&["ready", "disabled", "failed"]);
const S_COMPANY: Shape = Shape::Obj(&[
    (
        "partStates",
        Shape::Obj(&[
            ("staff", S_PART_STATE),
            ("cover", S_PART_STATE),
            ("marketing", S_PART_STATE),
            ("tax", S_PART_STATE),
            ("licences", S_PART_STATE),
        ]),
    ),
    ("model", Shape::EnumStr(&["rlo-company-v1"])),
    ("sites", Shape::Array(&S_COMPANY_SITE)),
    (
        "parts",
        Shape::Obj(&[
            ("staff", Shape::Bool),
            ("cover", Shape::Bool),
            ("marketing", Shape::Bool),
            ("tax", Shape::Bool),
            ("licences", Shape::Bool),
        ]),
    ),
    ("newHireWageFactorThousandths", Shape::Int),
    ("sickShareThousandthsByPolicy", Shape::Array(&S_INT)),
    ("sickFallbackDayHours", Shape::Int),
    (
        "newSiteDefaults",
        Shape::Obj(&[
            ("raiseHourlyCents", Shape::Int),
            ("sickPayPolicy", Shape::Int),
            ("cover", Shape::EnumStr(&["none"])),
            ("campaign", Shape::EnumStr(&["none"])),
            ("hiddenCashShareThousandths", Shape::Int),
        ]),
    ),
    (
        "accountant",
        Shape::Obj(&[
            ("tier", Shape::Int),
            ("monthlyFeeCents", Shape::Int),
            ("nextDay", Shape::Int),
            ("monthDays", Shape::Int),
        ]),
    ),
    (
        "coverTerms",
        Shape::Obj(&[
            ("baseMoney", Shape::Array(&S_INT)),
            ("takingsShareThousandths", Shape::Array(&S_INT)),
            ("insurerPriceThousandths", Shape::Array(&S_INT)),
            ("incomePerPoint", Shape::Array(&S_INT)),
            ("districtMinThousandths", Shape::Int),
            ("districtMaxThousandths", Shape::Int),
            ("claimLoadingThousandths", Shape::Int),
            ("termDays", Shape::Int),
        ]),
    ),
    ("statementInclusion", Shape::Array(&S_COMPANY_INCLUSION)),
]);

const S_REQ_TYPE: Shape = Shape::Obj(&[("typeId", Shape::Text), ("licenceNeedsMask", Shape::Int)]);
const S_REQ_LICENCE: Shape = Shape::Obj(&[
    ("kind", Shape::Int),
    ("feeCents", Shape::Int),
    ("termDays", Shape::Int),
    ("closesWhenMissing", Shape::Bool),
]);
const S_REQUIREMENTS: Shape = Shape::Obj(&[
    ("model", Shape::EnumStr(&["rlo-opening-requirements-v1"])),
    ("types", Shape::Array(&S_REQ_TYPE)),
    ("licences", Shape::Array(&S_REQ_LICENCE)),
    (
        "lateOpeningHours",
        Shape::Obj(&[
            ("before", Shape::Int),
            ("after", Shape::Int),
            ("permitKind", Shape::Int),
        ]),
    ),
    ("permitValidity", Shape::EnumStr(&["untilDay-inclusive"])),
    ("newSiteGraceDays", Shape::Int),
    (
        "paymentBasis",
        Shape::EnumStr(&["startup-then-term-renewal"]),
    ),
    ("internetNeeds", Shape::Array(&S_TEXT)),
]);

const S_EDU_ENROLLMENT: Shape = Shape::Obj(&[
    ("status", Shape::Text),
    ("paidCents", Shape::Int),
    ("loanCents", Shape::Int),
    ("installmentsPaid", Shape::Int),
    ("installmentsTotal", Shape::Int),
    ("owedCents", Shape::Int),
    ("startDay", Shape::Int),
    ("mode", Shape::Int),
    ("onLoan", Shape::Bool),
]);
const S_EDU_INSTALLMENT: Shape = Shape::Obj(&[
    ("index", Shape::Int),
    ("afterSessions", Shape::Int),
    ("amountCents", Shape::Uint),
]);
const S_EDU_QUOTE: Shape = Shape::Obj(&[
    ("mode", Shape::Int),
    ("loan", Shape::Bool),
    ("immediateCashCents", Shape::Uint),
    ("totalFeeCents", Shape::Uint),
    ("installmentsTotal", Shape::Int),
    ("installments", Shape::Array(&S_EDU_INSTALLMENT)),
    ("futurePriceBasis", Shape::EnumStr(&["captured-level"])),
    (
        "quoteStatus",
        Shape::EnumStr(&["ok", "ineligible", "unknown"]),
    ),
    ("reason", Shape::Nullable(&S_TEXT)),
    ("feeNowCents", Shape::Int),
    ("grantCents", Shape::Int),
    ("grantThousandths", Shape::Int),
    ("retakeCents", Shape::Int),
    ("approximateDurationDays", Shape::Int),
    ("daysMask", Shape::Int),
    ("startHour", Shape::Int),
]);
const S_EDU_COURSE: Shape = Shape::Obj(&[
    ("courseId", Shape::Int),
    ("offered", Shape::Bool),
    ("qualified", Shape::Bool),
    ("prerequisitesMet", Shape::Bool),
    ("enrollment", Shape::Nullable(&S_EDU_ENROLLMENT)),
    ("quotes", Shape::Array(&S_EDU_QUOTE)),
    (
        "timetable",
        Shape::Obj(&[
            ("daysMask", Shape::Int),
            ("startHour", Shape::Int),
            ("hours", Shape::Int),
            ("sessions", Shape::Int),
            ("homework", Shape::Int),
        ]),
    ),
]);
const S_EDUCATION: Shape = Shape::Obj(&[
    ("model", Shape::EnumStr(&["rlo-education-v1"])),
    (
        "quoteBasis",
        Shape::EnumStr(&["captured-settings-cash-and-loan-room"]),
    ),
    ("courses", Shape::Array(&S_EDU_COURSE)),
    ("loanOwedCents", Shape::Uint),
    ("loanRateBasisPointsPerYear", Shape::Int),
    ("completionGuarantee", Shape::Bool),
]);

const S_FOOTFALL_SITE: Shape = Shape::Obj(&[
    ("address", S_ADDRESS),
    ("status", Shape::EnumStr(&["ready", "unavailable"])),
    ("ownPromotion", Shape::Nullable(&S_INT)),
    ("writtenPromotion", Shape::Nullable(&S_INT)),
    ("registrationPromotionAtCapture", Shape::Nullable(&S_INT)),
    ("issuePercent", Shape::Nullable(&S_INT)),
    ("ambientPercent", Shape::Nullable(&S_INT)),
    ("interiorPercent", Shape::Nullable(&S_INT)),
    ("cityPercent", Shape::Int),
    ("companyPercent", Shape::Int),
    ("baseMultiplier", Shape::Nullable(&S_DECIMAL)),
]);
const S_PT_DISTRICT: Shape = Shape::Obj(&[
    ("districtId", Shape::Text),
    ("priceIndex", Shape::Nullable(&S_DECIMAL)),
    ("toleranceThousandths", Shape::Int),
    ("cyclePercent", Shape::Int),
    ("districtPercent", Shape::Int),
]);
const S_PT_ITEM: Shape = Shape::Obj(&[("itemId", Shape::Text), ("marketAmount", Shape::Decimal)]);
const S_PT_MONOPOLY: Shape = Shape::Obj(&[("itemId", Shape::Text), ("districtId", Shape::Text)]);
const S_PRICE_TOLERANCE: Shape = Shape::Obj(&[
    (
        "marketSource",
        Shape::EnumStr(&["city-find-goods-captured-item"]),
    ),
    (
        "marketBasis",
        Shape::EnumStr(&["item-field-before-market-index-and-multiplier"]),
    ),
    ("districts", Shape::Array(&S_PT_DISTRICT)),
    ("items", Shape::Array(&S_PT_ITEM)),
    ("monopolies", Shape::Array(&S_PT_MONOPOLY)),
    ("bearsMinThousandths", Shape::Int),
    ("bearsMaxThousandths", Shape::Int),
    ("monopolyAllowanceThousandths", Shape::Int),
    ("overBandThousandths", Shape::Int),
    ("underGainPercent", Shape::Int),
    ("overLossPerPercent", Shape::Int),
    ("overLossMaxPercent", Shape::Int),
    ("footfallMinPercent", Shape::Int),
    ("footfallMaxPercent", Shape::Int),
    ("footfallQuietPercent", Shape::Int),
    ("ratioRounding", Shape::Text),
]);
const S_FOOTFALL: Shape = Shape::Obj(&[
    (
        "terms",
        Shape::Obj(&[
            ("issueMin", Shape::Int),
            ("issueMax", Shape::Int),
            ("ambientMin", Shape::Int),
            ("ambientMax", Shape::Int),
            ("interiorMin", Shape::Int),
            ("interiorMax", Shape::Int),
            ("promotionMin", Shape::Int),
            ("promotionMax", Shape::Int),
            ("promotionCoefficient", Shape::Decimal),
            ("rounding", Shape::EnumStr(&["float32-add-half-truncate"])),
        ]),
    ),
    ("model", Shape::EnumStr(&["rlo-footfall-v1"])),
    ("sites", Shape::Array(&S_FOOTFALL_SITE)),
    ("priceTolerance", Shape::Nullable(&S_PRICE_TOLERANCE)),
    (
        "futureAssumption",
        Shape::EnumStr(&["captured-city-settings-held-constant"]),
    ),
]);

const S_INT_DISTRICT: Shape = Shape::Obj(&[
    ("districtId", Shape::Text),
    ("income", Shape::Int),
    ("nativeMinimum", Shape::Int),
    ("requiredScore", Shape::Int),
]);
const S_INT_SITE: Shape = Shape::Obj(&[
    ("address", S_ADDRESS),
    ("overall", Shape::Int),
    ("decor", Shape::Int),
    ("interior", Shape::Int),
    ("requiredScore", Shape::Int),
    ("footfallPercent", Shape::Int),
    ("priceToleranceThousandths", Shape::Int),
    ("basketThousandths", Shape::Int),
    ("rampThousandths", Shape::Int),
    ("standardFromDay", Shape::Int),
    ("officeBoostThousandths", Shape::Int),
    ("fitting", Shape::Bool),
    ("saleStop", Shape::Text),
]);
const S_INT_ITEM: Shape = Shape::Obj(&[
    ("itemId", Shape::Text),
    ("category", Shape::Int),
    ("seat", Shape::Bool),
    ("table", Shape::Bool),
    ("kitchen", Shape::Bool),
]);
const S_INTERIORS: Shape = Shape::Obj(&[
    ("model", Shape::EnumStr(&["rlo-interiors-v1"])),
    ("districts", Shape::Array(&S_INT_DISTRICT)),
    ("sites", Shape::Array(&S_INT_SITE)),
    ("items", Shape::Array(&S_INT_ITEM)),
    (
        "terms",
        Shape::Obj(&[
            ("standardScaleThousandths", Shape::Int),
            ("decorMille", Shape::Int),
            ("priceScaleThousandths", Shape::Int),
            ("interiorShareThousandths", Shape::Int),
            ("shortPointsPerPercent", Shape::Int),
            ("shortFootfallMaxPercent", Shape::Int),
            ("overPointsPerPercent", Shape::Int),
            ("overFootfallMaxPercent", Shape::Int),
            ("bearsOverMaxThousandths", Shape::Int),
            ("basketFullAt", Shape::Int),
            ("basketMostPoorThousandths", Shape::Int),
            ("basketMostRichThousandths", Shape::Int),
            ("standardLeast", Shape::Int),
            ("standardMost", Shape::Int),
            ("graceDays", Shape::Int),
            ("rampDays", Shape::Int),
            ("repeatShareThousandths", Shape::Int),
            ("repeatMost", Shape::Int),
            ("targetLeast", Shape::Int),
            ("targetFromSqm", Shape::Int),
            ("targetSqmPerPoint", Shape::Int),
            ("targetMost", Shape::Int),
            ("varietyFrom", Shape::Int),
            ("varietyMost", Shape::Int),
            ("incomeLeast", Shape::Int),
            ("incomeMost", Shape::Int),
            ("footfallLeast", Shape::Int),
            ("footfallMost", Shape::Int),
            ("maxDecorMille", Shape::Int),
            ("officeBoostMost", Shape::Int),
            ("basketOfficeMost", Shape::Int),
            ("basket", Shape::Bool),
            ("categoryIds", Shape::Array(&S_TEXT)),
            ("itemPoints", Shape::Array(&S_INT)),
            ("capShareThousandths", Shape::Array(&S_INT)),
        ]),
    ),
    (
        "hypotheticalDecorCoverage",
        Shape::EnumStr(&["catalogue-items"]),
    ),
]);

const S_CLOSURE_ROW: Shape = Shape::Obj(&[
    ("address", S_ADDRESS),
    ("source", Shape::Text),
    ("fromDay", Shape::Nullable(&S_INT)),
    ("untilDay", Shape::Int),
    ("untilHour", Shape::Int),
    ("end", Shape::EnumStr(&["observed-hold"])),
    ("mayRenew", Shape::Bool),
]);
const S_CLOSURES: Shape = Shape::Obj(&[
    ("rows", Shape::Array(&S_CLOSURE_ROW)),
    ("futureEvents", Shape::EnumStr(&["risk-not-predicted"])),
    ("coverage", Shape::EnumStr(&["owner-holds"])),
]);

const S_BANK: Shape = Shape::Obj(&[
    ("bankId", Shape::Text),
    ("address", S_ADDRESS),
    ("capCents", Shape::Uint),
    ("annualRatePercent", Shape::Decimal),
    ("termDays", Shape::Int),
    ("debtBasis", Shape::EnumStr(&["native-loans"])),
    (
        "wealthBasis",
        Shape::EnumStr(&["native-wealth-before-loans"]),
    ),
    (
        "profitBasis",
        Shape::EnumStr(&["native-statement-daily-income"]),
    ),
    ("incomeTermShareThousandths", Shape::Int),
    ("securedAccountRulesApply", Shape::Bool),
    (
        "securedCapTreatment",
        Shape::EnumStr(&["included-in-effective-cap"]),
    ),
    ("tutorialMinimumCents", Shape::Uint),
    ("nativeDebtAtBankCents", Shape::Uint),
]);
const S_BANK_TERMS: Shape = Shape::Obj(&[
    ("model", Shape::EnumStr(&["rlo-native-bank-terms-v1"])),
    (
        "quoteBasis",
        Shape::EnumStr(&["captured-rating-and-settings"]),
    ),
    ("banks", Shape::Array(&S_BANK)),
    ("additionalCreditIncluded", Shape::Bool),
    ("principalIsExpense", Shape::Bool),
]);

const S_OUTSIDE_ROW: Shape = Shape::Obj(&[
    ("scope", Shape::EnumStr(&["place", "company"])),
    ("address", Shape::Nullable(&S_ADDRESS)),
    (
        "category",
        Shape::EnumStr(&[
            "utilities.power",
            "utilities.water",
            "utilities.internet",
            "cover.premium",
            "cover.excess",
            "tax.accountant",
            "tax.penalty",
            "tax.rebate",
            "tax.backtax",
            "racket",
            "repair",
            "other",
        ]),
    ),
    ("basis", Shape::EnumStr(&["paid", "accrued", "owed"])),
    ("fromDay", Shape::Int),
    ("toDay", Shape::Int),
    ("cents", Shape::Int),
]);
const S_DEDUCTION_LABEL: Shape = Shape::Obj(&[
    ("label", Shape::Text),
    ("kind", Shape::EnumStr(&["recurring", "once"])),
]);
const S_OUTSIDE_STATEMENTS: Shape = Shape::Obj(&[
    ("rows", Shape::Array(&S_OUTSIDE_ROW)),
    (
        "coverage",
        Shape::EnumStr(&["partial", "complete", "unavailable"]),
    ),
    ("knownOmittedCategories", Shape::Array(&S_TEXT)),
    ("recurringDeductionLabels", Shape::Array(&S_DEDUCTION_LABEL)),
    ("unclassifiedDeductionLabels", Shape::Array(&S_TEXT)),
    ("balancesAreSeparate", Shape::Bool),
    ("taxEffectsOutsideNativeForecast", Shape::Array(&S_TEXT)),
]);

const S_OWNERSHIP_OP: Shape = Shape::Obj(&[
    ("schemaVersion", Shape::EnumInt(&[1])),
    (
        "decision",
        Shape::EnumStr(&["allowed", "conditional", "refused", "unknown"]),
    ),
    ("owner", Shape::Text),
    ("task", Shape::Text),
    ("reasons", Shape::Array(&S_TEXT)),
    ("effects", Shape::Array(&S_TEXT)),
]);
const S_OWNERSHIP_TARGET: Shape = Shape::Obj(&[
    ("address", S_ADDRESS),
    (
        "operations",
        Shape::Obj(&[
            ("schedule", S_OWNERSHIP_OP),
            ("hire", S_OWNERSHIP_OP),
            ("wholesale", S_OWNERSHIP_OP),
            ("rent", S_OWNERSHIP_OP),
        ]),
    ),
]);
const S_OWNERSHIP: Shape = Shape::Obj(&[
    ("targets", Shape::Array(&S_OWNERSHIP_TARGET)),
    ("authorization", Shape::EnumStr(&["live-query-required"])),
    ("managersEnabled", Shape::Bool),
    ("estateEnabled", Shape::Bool),
]);

fn validate_decimal(value: &JsonValue) -> Result<(), String> {
    let Some(s) = value.as_str() else {
        return Err("Invalid companion decimal".to_string());
    };
    if s.is_empty() || s.chars().count() > 64 {
        return Err("Invalid companion decimal".to_string());
    }
    let b = s.as_bytes();
    let mut i = 0;
    let neg = if b[i] == b'-' {
        i += 1;
        true
    } else {
        false
    };
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_end = i;
    let (frac_start, frac_end) = if i < b.len() && b[i] == b'.' {
        i += 1;
        let fs = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        (fs, i)
    } else {
        (i, i)
    };
    if int_end == int_start && frac_end == frac_start {
        return Err("Invalid companion decimal".to_string());
    }
    let mut exp_val: i64 = 0;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let exp_neg = if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            let is_neg = b[i] == b'-';
            i += 1;
            is_neg
        } else {
            false
        };
        let es = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == es {
            return Err("Invalid companion decimal".to_string());
        }
        let exp_str = std::str::from_utf8(&b[es..i]).map_err(|_| "Invalid companion decimal")?;
        let parsed: i64 = exp_str
            .parse()
            .map_err(|_| "Unbounded companion decimal".to_string())?;
        exp_val = if exp_neg {
            parsed.checked_neg().ok_or("Unbounded companion decimal")?
        } else {
            parsed
        };
    }
    if i != b.len() {
        return Err("Invalid companion decimal".to_string());
    }

    let mut digits = Vec::with_capacity((int_end - int_start) + (frac_end - frac_start));
    digits.extend_from_slice(&b[int_start..int_end]);
    digits.extend_from_slice(&b[frac_start..frac_end]);
    let int_len = (int_end - int_start) as i64;
    let first_nz = digits.iter().position(|&d| d != b'0');
    let binary: f64 = s
        .parse()
        .map_err(|_| "Invalid companion decimal".to_string())?;
    if !binary.is_finite() {
        return Err("Unbounded companion decimal".to_string());
    }
    let Some(first_nz) = first_nz else {
        return Ok(());
    };
    if neg || binary == 0.0 {
        return Err("Unbounded companion decimal".to_string());
    }
    let mut sig = &digits[first_nz..];
    while sig.len() > 1 && sig[sig.len() - 1] == b'0' {
        sig = &sig[..sig.len() - 1];
    }
    let exp10 = exp_val
        .checked_add(int_len - 1 - (first_nz as i64))
        .ok_or("Unbounded companion decimal")?;
    if exp10 > 15 {
        return Err("Unbounded companion decimal".to_string());
    }
    if exp10 == 15 && sig > b"9007199254740991" {
        return Err("Unbounded companion decimal".to_string());
    }
    Ok(())
}

fn check_shape(value: &JsonValue, shape: &Shape) -> Result<(), String> {
    match shape {
        Shape::Obj(fields) => {
            let Some(obj) = value.as_object() else {
                return Err("Expected companion object".to_string());
            };
            for &(key, ref child) in *fields {
                let child_val = obj
                    .get(key)
                    .ok_or_else(|| format!("Missing companion field {key}"))?;
                check_shape(child_val, child)?;
            }
            Ok(())
        }
        Shape::Nullable(inner) => {
            if value.is_null() {
                Ok(())
            } else {
                check_shape(value, inner)
            }
        }
        Shape::EnumStr(choices) => {
            let Some(s) = value.as_str() else {
                return Err("Unsupported companion model or enum".to_string());
            };
            if choices.contains(&s) {
                Ok(())
            } else {
                Err("Unsupported companion model or enum".to_string())
            }
        }
        Shape::EnumInt(choices) => {
            let Some(i) = json_strict_int(value) else {
                return Err("Unsupported companion model or enum".to_string());
            };
            if choices.contains(&i) {
                Ok(())
            } else {
                Err("Unsupported companion model or enum".to_string())
            }
        }
        Shape::Array(elem) => {
            let Some(arr) = value.as_array() else {
                return Err("Expected bounded companion array".to_string());
            };
            if arr.len() > MAX_ROWS {
                return Err("Expected bounded companion array".to_string());
            }
            for item in arr {
                check_shape(item, elem)?;
            }
            Ok(())
        }
        Shape::Int => {
            integer(value, -MAX_INT, MAX_INT)?;
            Ok(())
        }
        Shape::Uint => {
            integer(value, 0, MAX_INT)?;
            Ok(())
        }
        Shape::Bool => {
            boolean(value)?;
            Ok(())
        }
        Shape::Text => {
            text(value)?;
            Ok(())
        }
        Shape::Decimal => validate_decimal(value),
    }
}

fn address_key(row: &Map<String, JsonValue>) -> Result<(String, i64), String> {
    let addr = row
        .get("address")
        .and_then(|v| v.as_object())
        .ok_or("Missing address")?;
    let num = integer(addr.get("number").ok_or("Missing number")?, 0, 1_000_000)?;
    let st = text(addr.get("street").ok_or("Missing street")?)?.to_string();
    Ok((st, num))
}

fn unique_field(data: &Map<String, JsonValue>, field: &str, keys: &[&str]) -> Result<(), String> {
    let Some(val) = data.get(field) else {
        return Ok(());
    };
    rows(val, |row| {
        let mut tuple = Vec::with_capacity(keys.len());
        for &k in keys {
            let v = row.get(k).ok_or("Missing identity key")?;
            let encoded = match v {
                JsonValue::String(s) => format!("s:{s}"),
                JsonValue::Bool(b) => format!("b:{b}"),
                JsonValue::Number(n) => format!("n:{n}"),
                JsonValue::Null => "null".to_string(),
                other => other.to_string(),
            };
            tuple.push(encoded);
        }
        Ok(tuple)
    })?;
    Ok(())
}

fn check_identities(name: &str, data: &Map<String, JsonValue>) -> Result<(), String> {
    for field in ["sites", "targets"] {
        if let Some(val) = data.get(field) {
            rows(val, address_key)?;
        }
    }
    unique_field(data, "items", &["itemId"])?;
    unique_field(data, "districts", &["districtId"])?;
    unique_field(data, "types", &["typeId"])?;
    unique_field(data, "typeKinds", &["typeId"])?;
    unique_field(data, "licences", &["kind"])?;
    match name {
        "utilities" => {
            rows(&data["accounts"], |row| {
                let (st, num) = address_key(row)?;
                let svc = row["service"].as_str().unwrap_or("").to_string();
                Ok((st, num, svc))
            })?;
            rows(&data["graceAddresses"], |row| {
                let st = text(row.get("street").ok_or("Missing street")?)?.to_string();
                let num = integer(row.get("number").ok_or("Missing number")?, 0, 1_000_000)?;
                Ok((st, num))
            })?;
            let inet = data["internet"].as_object().ok_or("Missing internet")?;
            unique_field(inet, "providers", &["provider"])?;
            for provider in inet["providers"].as_array().unwrap() {
                unique_field(provider.as_object().unwrap(), "plans", &["plan"])?;
            }
            let terms = data["terms"].as_object().ok_or("Missing terms")?;
            integer(&terms["monthDays"], 1, 1_000_000)?;
            integer(&terms["yearDays"], 1, 1_000_000)?;
        }
        "company" => {
            unique_field(data, "statementInclusion", &["costKind"])?;
            for site in data["sites"].as_array().unwrap() {
                let sobj = site.as_object().unwrap();
                unique_field(sobj, "raises", &["employeeId"])?;
                unique_field(sobj, "cover", &["kind"])?;
                unique_field(sobj, "licences", &["kind"])?;
                for policy in sobj["cover"].as_array().unwrap() {
                    unique_field(policy.as_object().unwrap(), "quotes", &["insurer"])?;
                }
            }
        }
        "education" => {
            unique_field(data, "courses", &["courseId"])?;
            for course in data["courses"].as_array().unwrap() {
                let cobj = course.as_object().unwrap();
                integer(&cobj["courseId"], 0, 1_000_000)?;
                unique_field(cobj, "quotes", &["mode", "loan"])?;
                for quote in cobj["quotes"].as_array().unwrap() {
                    let qobj = quote.as_object().unwrap();
                    integer(&qobj["mode"], 0, 2)?;
                    unique_field(qobj, "installments", &["index"])?;
                }
            }
        }
        "footfall" => {
            if let Some(model) = data["priceTolerance"].as_object() {
                unique_field(model, "items", &["itemId"])?;
                unique_field(model, "districts", &["districtId"])?;
                unique_field(model, "monopolies", &["itemId", "districtId"])?;
            }
            for site in data["sites"].as_array().unwrap() {
                let sobj = site.as_object().unwrap();
                if sobj["status"].as_str() == Some("ready") {
                    for k in [
                        "ownPromotion",
                        "writtenPromotion",
                        "registrationPromotionAtCapture",
                        "issuePercent",
                        "ambientPercent",
                        "interiorPercent",
                        "baseMultiplier",
                    ] {
                        if sobj[k].is_null() {
                            return Err("Ready footfall has missing captured fields".to_string());
                        }
                    }
                }
            }
        }
        "bankTerms" => {
            unique_field(data, "banks", &["bankId"])?;
            rows(&data["banks"], address_key)?;
        }
        "interiors" => {
            for item in data["items"].as_array().unwrap() {
                let cat = item["category"].as_i64().unwrap_or(-1);
                if !(0..=6).contains(&cat) && cat != 255 {
                    return Err("Unknown decor category".to_string());
                }
            }
        }
        "outsideStatements" => {
            for row in data["rows"].as_array().unwrap() {
                let robj = row.as_object().unwrap();
                let is_place = robj["scope"].as_str() == Some("place");
                let has_addr = !robj["address"].is_null();
                let from_day = robj["fromDay"].as_i64().unwrap_or(0);
                let to_day = robj["toDay"].as_i64().unwrap_or(0);
                if is_place != has_addr || from_day > to_day {
                    return Err("Invalid outside statement scope or window".to_string());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn shape_of(name: &str) -> Option<&'static Shape> {
    match name {
        "utilities" => Some(&S_UTILITIES),
        "prices" => Some(&S_PRICES),
        "company" => Some(&S_COMPANY),
        "requirements" => Some(&S_REQUIREMENTS),
        "education" => Some(&S_EDUCATION),
        "footfall" => Some(&S_FOOTFALL),
        "interiors" => Some(&S_INTERIORS),
        "closures" => Some(&S_CLOSURES),
        "bankTerms" => Some(&S_BANK_TERMS),
        "outsideStatements" => Some(&S_OUTSIDE_STATEMENTS),
        "ownership" => Some(&S_OWNERSHIP),
        _ => None,
    }
}

pub fn validate(name: &str, data: &JsonValue) -> Result<JsonValue, String> {
    let shape = shape_of(name).ok_or_else(|| format!("Unknown RLO planning module {name}"))?;
    bounded(data, 0)?;
    check_shape(data, shape)?;
    let obj = data.as_object().ok_or("Expected companion object")?;
    check_identities(name, obj)?;
    Ok(data.clone())
}

macro_rules! planning_validator {
    ($fn_name:ident, $mod_name:literal) => {
        fn $fn_name(data: &JsonValue) -> Result<JsonValue, String> {
            validate($mod_name, data)
        }
    };
}

planning_validator!(v_utilities, "utilities");
planning_validator!(v_prices, "prices");
planning_validator!(v_company, "company");
planning_validator!(v_requirements, "requirements");
planning_validator!(v_education, "education");
planning_validator!(v_footfall, "footfall");
planning_validator!(v_interiors, "interiors");
planning_validator!(v_closures, "closures");
planning_validator!(v_bank_terms, "bankTerms");
planning_validator!(v_outside_statements, "outsideStatements");
planning_validator!(v_ownership, "ownership");

pub const VALIDATORS: &[(&str, ValidatorFn)] = &[
    ("utilities", v_utilities),
    ("prices", v_prices),
    ("company", v_company),
    ("requirements", v_requirements),
    ("education", v_education),
    ("footfall", v_footfall),
    ("interiors", v_interiors),
    ("closures", v_closures),
    ("bankTerms", v_bank_terms),
    ("outsideStatements", v_outside_statements),
    ("ownership", v_ownership),
];
