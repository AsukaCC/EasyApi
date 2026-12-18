use super::*;
const NIL: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Clone, Copy)]
pub(super) enum GroupBy {
    Platform,
    PlatformModel,
    PlatformGroup,
    PlatformGroupModel,
}
impl GroupBy {
    pub(super) fn parse(query: &str) -> Result<Self, Error> {
        let raw = form_urlencoded::parse(query.as_bytes())
            .find(|(k, _)| k == "group_by")
            .map(|(_, v)| v)
            .unwrap_or_default();
        match raw.trim() {
            "" | "platform_group" => Ok(Self::PlatformGroup),
            "platform_model" => Ok(Self::PlatformModel),
            "platform" => Ok(Self::Platform),
            "platform_group_model" => Ok(Self::PlatformGroupModel),
            _ => Err(Error::Invalid(format!(
                "invalid channel monitor v2 group_by: {raw}"
            ))),
        }
    }
    pub(super) fn has_group(self) -> bool {
        matches!(self, Self::PlatformGroup | Self::PlatformGroupModel)
    }
    pub(super) fn has_model(self) -> bool {
        matches!(self, Self::PlatformModel | Self::PlatformGroupModel)
    }
    fn name(self) -> &'static str {
        match self {
            Self::Platform => "platform",
            Self::PlatformModel => "platform_model",
            Self::PlatformGroup => "platform_group",
            Self::PlatformGroupModel => "platform_group_model",
        }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct Group {
    id: String,
    name: String,
    platform: String,
    rate_units: i64,
    active: bool,
}
pub(super) async fn seed(
    db: &mut SqliteConnection,
    rows: &mut BTreeMap<Key, Series>,
    cfg: &Document,
    w: &Window,
    by: GroupBy,
) -> Result<BTreeMap<String, Group>, Error> {
    // Historical traffic retains the group's name after archival. Only active
    // groups supply configured empty rows and a base multiplier.
    let groups: BTreeMap<_, _> = if by.has_group() {
        sqlx::query_as::<_,Group>("SELECT id,name,lower(coalesce(nullif(trim(platform),''),'unknown')) platform,rate_units,
            status='active' AND deleted_at IS NULL active FROM groups
            WHERE (json_array_length(?1)=0 OR id IN (SELECT value FROM json_each(?1)))
              AND (json_array_length(?2)=0 OR id IN (SELECT value FROM json_each(?2)))")
            .bind(json!(cfg.group_ids).to_string()).bind(json!(w.groups).to_string()).fetch_all(db).await?
            .into_iter().map(|g|(g.id.clone(),g)).collect()
    } else {
        BTreeMap::new()
    };
    for p in cfg
        .platforms
        .iter()
        .flatten()
        .filter(|p| p.enabled && (w.platforms.is_empty() || w.platforms.contains(&p.platform)))
    {
        let mut models = Vec::new();
        if by.has_model() {
            let configured = p.models.as_deref().unwrap_or_default();
            models.extend(
                if configured.is_empty() {
                    w.models.iter()
                } else {
                    configured.iter()
                }
                .filter(|m| w.models.is_empty() || w.models.contains(m))
                .map(String::as_str),
            );
        }
        if models.is_empty() {
            models.push("");
        }
        let mut seed_group = |id: &str, rate_units: i64| {
            for &model in &models {
                rows.entry(Key {
                    whole: true,
                    platform: p.platform.clone(),
                    display_model: model.into(),
                    group_id: id.into(),
                    ..Key::default()
                })
                .or_default()
                .rate_units = rate_units;
            }
        };
        if by.has_group() {
            for g in groups
                .values()
                .filter(|g| g.active && g.platform == p.platform && g.id != NIL)
            {
                seed_group(&g.id, g.rate_units);
            }
        } else {
            seed_group("", 0);
        }
    }
    Ok(groups)
}

pub(super) fn render(
    by: GroupBy,
    groups: BTreeMap<String, Group>,
    rows: BTreeMap<Key, Series>,
    w: &Window,
    coverage: Coverage,
    viewer: Viewer,
    limits: &Thresholds,
) -> Result<Value, Error> {
    let minutes = coverage.minutes();
    let mut items = BTreeMap::new();
    let mut buckets = BTreeMap::<_, Vec<Value>>::new();
    // Key orders bucket records by time before whole-window records.
    for (key, series) in rows {
        let g = groups.get(&key.group_id);
        let group_name = g.map(|g| g.name.as_str()).unwrap_or_default();
        let dimension = (key.platform, group_name, key.group_id, key.display_model);
        if !key.whole {
            let (_, m, h) = series.render(w.bucket as f64 / 60.0, viewer, limits)?;
            buckets
                .entry(dimension)
                .or_default()
                .push(json!({"bucket_start":timestamp(key.time_us)?,"metrics":m,"health":h}));
            continue;
        }
        let (_, metrics, health) = series.render(minutes, viewer, limits)?;
        let points = buckets.remove(&dimension).unwrap_or_default();
        let mut row = json!({"platform":dimension.0,"rate_multiplier":crate::groups::account_rate_number(series.rate_units),"metrics":metrics,"health":health,"buckets":points});
        if !group_name.is_empty() {
            row["group_name"] = json!(group_name);
        }
        if !dimension.2.is_empty() {
            row["group_id"] = json!(dimension.2);
        }
        if !dimension.3.is_empty() {
            row["model"] = json!(dimension.3);
        }
        items.insert(dimension, row);
    }
    Ok(
        json!({"group_by":by.name(),"coverage":coverage.document,"items":items.into_values().collect::<Vec<_>>() }),
    )
}
