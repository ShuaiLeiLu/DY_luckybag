use std::collections::HashSet;

use futures_util::stream;
use serde::Serialize;
use tokio::task::AbortHandle;

use super::*;

const AUTO_DELAY: Duration = Duration::from_millis(1500);
const CDP_TIMEOUT: Duration = Duration::from_secs(3);
const WINDOW_PARALLELISM: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Box,
    Diagonal,
    Flexable,
}

impl Mode {
    fn parse(value: &Value) -> Option<Self> {
        match value.as_str()?.trim().to_ascii_lowercase().as_str() {
            "box" => Some(Self::Box),
            "diagonal" => Some(Self::Diagonal),
            "flexable" => Some(Self::Flexable),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Diagonal => "diagonal",
            Self::Flexable => "flexable",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Bounds {
    left: i64,
    top: i64,
    width: i64,
    height: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Layout {
    origin: Bounds,
    columns: usize,
    spacing_x: i64,
    spacing_y: i64,
    offset_x: i64,
    offset_y: i64,
    descending: bool,
}

impl Layout {
    fn read(value: &Value, saved: bool) -> Self {
        let number = |key: &str, default, min: i64, max: i64| {
            let parsed = value.get(key).and_then(|raw| match raw {
                Value::String(text) if saved => match text.trim() {
                    "" => Some(0.0),
                    text => text.parse().ok(),
                },
                Value::Bool(flag) if saved => Some(if *flag { 1.0 } else { 0.0 }),
                Value::Null if saved => Some(0.0),
                _ => raw.as_f64(),
            });
            parsed
                .filter(|number| number.is_finite())
                .map_or(default, |number| (number.round() as i64).clamp(min, max))
        };
        let order = value["orderBy"].as_str().unwrap_or_default();
        Self {
            origin: Bounds {
                left: number("startX", 0, 0, 10000),
                top: number("startY", 0, 0, 10000),
                width: number("width", 431, 100, 5000),
                height: number("height", 378, 100, 5000),
            },
            columns: number("col", 5, 1, 200) as usize,
            spacing_x: number("spaceX", 5, 0, 1000),
            spacing_y: number("spaceY", 5, 0, 1000),
            offset_x: number("offsetX", 20, 0, 200),
            offset_y: number("offsetY", 20, 0, 200),
            descending: if saved {
                order == "desc"
            } else {
                order.trim().eq_ignore_ascii_case("desc")
            },
        }
    }

    fn fixed(self, mode: Mode, total: usize, index: usize) -> Bounds {
        let index = index as i64;
        if mode == Mode::Diagonal {
            return Bounds {
                left: self.origin.left + index * self.offset_x,
                top: self.origin.top + index * self.offset_y,
                width: 800,
                height: 600,
            };
        }
        let total = total.max(1);
        let root = total.isqrt();
        let columns = root + usize::from(root * root != total);
        let rows = total.div_ceil(columns) as i64;
        let columns = columns as i64;
        let width = ((1920 - (columns - 1) * self.spacing_x) / columns).max(100);
        let height = ((1040 - (rows - 1) * self.spacing_y) / rows).max(100);
        Bounds {
            left: self.origin.left + (index % columns) * (width + self.spacing_x),
            top: self.origin.top + (index / columns) * (height + self.spacing_y),
            width,
            height,
        }
    }
}

#[derive(Default)]
pub(super) struct Automatic {
    generation: u64,
    revision: u64,
    layout: Option<Layout>,
    timer: Option<AbortHandle>,
}

impl Automatic {
    fn cancel(&mut self) {
        self.revision += 1;
        if let Some(timer) = self.timer.take() {
            timer.abort();
        }
    }

    pub(super) fn clear(&mut self) {
        self.layout = None;
        self.cancel();
    }
}

#[derive(Clone)]
struct External {
    window: Window,
    id: String,
}

#[derive(Default)]
pub(super) struct Registry {
    generation: u64,
    owner: Option<i64>,
    windows: HashMap<Profile, Window>,
    external: HashMap<i64, External>,
    browser_endpoint: Option<bitbrowser::Endpoint>,
}

impl Registry {
    pub(super) fn owner_for(&self, generation: u64) -> Option<i64> {
        (self.generation == generation)
            .then_some(self.owner)
            .flatten()
    }
}

struct Target {
    window: Window,
    slot: Slot,
    provider: Option<(Client, External)>,
}

impl Pool {
    pub(crate) fn with_browser_endpoint<T>(
        &self,
        generation: u64,
        update: impl FnOnce(&mut Option<bitbrowser::Endpoint>) -> T,
    ) -> Option<T> {
        let mut profiles = self.profiles.lock().unwrap();
        profiles.arrangement.owner_for(generation)?;
        (!profiles.stopped).then(|| update(&mut profiles.arrangement.browser_endpoint))
    }

    pub(crate) fn set_arrangement(
        self: &Arc<Self>,
        generation: u64,
        owner: Option<i64>,
        settings: Option<&Value>,
    ) {
        {
            let mut profiles = self.profiles.lock().unwrap();
            if !profiles.stopped && profiles.arrangement.generation != generation {
                profiles.arrangement = Registry {
                    generation,
                    owner,
                    ..Registry::default()
                };
            }
        }
        if let Some(value) = settings
            && value.get("windowAutoArrangeEnabled").is_none()
        {
            return;
        }
        let enabled = settings.filter(|value| match &value["windowAutoArrangeEnabled"] {
            Value::Bool(value) => *value,
            Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
            Value::String(value) => !value.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
            Value::Null => false,
        });
        let layout = enabled.map(|value| Layout::read(&value["windowBoundsConfig"], true));
        let mut automatic = self.automatic.lock().unwrap();
        if automatic.generation != generation || automatic.layout != layout {
            automatic.generation = generation;
            automatic.layout = layout;
            self.schedule(&mut automatic);
        }
    }

    pub(crate) fn set_auto_arrange_config(self: &Arc<Self>, generation: u64, config: &Value) {
        let enabled = config["enabled"].as_bool() == Some(true);
        let layout = enabled.then(|| Layout::read(config, true));
        let mut automatic = self.automatic.lock().unwrap();
        if automatic.generation != generation || automatic.layout != layout {
            automatic.generation = generation;
            automatic.layout = layout;
            self.schedule(&mut automatic);
        }
    }

    pub(super) fn remember_window(
        self: &Arc<Self>,
        generation: u64,
        profile: &Profile,
        window: Window,
    ) {
        if window.id <= 0 {
            return;
        }
        let mut profiles = self.profiles.lock().unwrap();
        let Some(owner) = profiles.arrangement.owner_for(generation) else {
            return;
        };
        if profiles.stopped {
            return;
        }
        let previous = profiles.arrangement.windows.insert(profile.clone(), window);
        if let Profile::BitBrowser(id) = profile {
            profiles.arrangement.external.insert(
                window.id,
                External {
                    window,
                    id: id.clone(),
                },
            );
        }
        let changed = previous.is_none_or(|previous| previous.id != window.id)
            && profiles.slots.contains_key(&(owner, profile.clone()));
        drop(profiles);
        if changed {
            self.windows_changed();
        }
    }

    pub(crate) fn remember_external_windows(&self, generation: u64, catalog: &Value) {
        let windows: Vec<_> = catalog
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|group| group["windows"].as_array().into_iter().flatten())
            .filter_map(|item| {
                let id = item["id"].as_i64()?;
                let external = item["externalId"].as_str()?.trim();
                if id <= 0 || external.is_empty() {
                    return None;
                }
                let seq = item["seq"]
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or_default();
                Some((
                    id,
                    External {
                        window: Window { id, seq },
                        id: external.into(),
                    },
                ))
            })
            .collect();
        let mut profiles = self.profiles.lock().unwrap();
        if !profiles.stopped && profiles.arrangement.generation == generation {
            profiles.arrangement.external.extend(windows);
        }
    }

    fn selected_external(&self, generation: u64, selected: &[i64]) -> Vec<External> {
        let profiles = self.profiles.lock().unwrap();
        if profiles.stopped || profiles.arrangement.generation != generation {
            return Vec::new();
        }
        let mut seen = HashSet::with_capacity(selected.len());
        selected
            .iter()
            .filter(|&&id| seen.insert(id))
            .filter_map(|id| profiles.arrangement.external.get(id).cloned())
            .collect()
    }

    pub(super) fn windows_changed(self: &Arc<Self>) {
        if !self.profiles.lock().unwrap().stopped {
            self.schedule(&mut self.automatic.lock().unwrap());
        }
    }

    fn schedule(self: &Arc<Self>, automatic: &mut Automatic) {
        automatic.cancel();
        let Some(layout) = automatic.layout else {
            return;
        };
        let generation = automatic.generation;
        let revision = automatic.revision;
        let pool = Arc::downgrade(self);
        automatic.timer = Some(
            tokio::spawn(async move {
                tokio::time::sleep(AUTO_DELAY).await;
                if let Some(pool) = pool.upgrade() {
                    pool.automatic_arrange(generation, revision, layout).await;
                }
            })
            .abort_handle(),
        );
    }

    fn current(&self, generation: u64, revision: Option<u64>) -> bool {
        let automatic = self.automatic.lock().unwrap();
        automatic.generation == generation && revision.is_none_or(|rev| automatic.revision == rev)
    }

    async fn automatic_arrange(&self, generation: u64, revision: u64, layout: Layout) {
        let _arranging = self.arranging.lock().await;
        {
            let mut automatic = self.automatic.lock().unwrap();
            if automatic.generation != generation || automatic.revision != revision {
                return;
            }
            automatic.timer.take();
        }
        let (targets, registered) = self.targets(generation, None, layout).await;
        if let Some((client, external)) = managed_external(&targets)
            && let Some(Some(endpoint)) =
                self.with_browser_endpoint(generation, |saved| saved.clone())
        {
            if self.current(generation, Some(revision)) {
                let _ = arrange_provider(&endpoint, client, external, Mode::Box, layout).await;
            }
            return;
        }
        self.arrange_local(
            targets,
            registered,
            generation,
            Some(revision),
            Mode::Box,
            layout,
        )
        .await;
    }

    async fn targets(
        &self,
        generation: u64,
        selected: Option<&HashSet<i64>>,
        layout: Layout,
    ) -> (Vec<Target>, usize) {
        let slots: Vec<_> = {
            let profiles = self.profiles.lock().unwrap();
            let Some(owner) = profiles.arrangement.owner_for(generation) else {
                return (Vec::new(), 0);
            };
            if profiles.stopped {
                return (Vec::new(), 0);
            }
            profiles
                .arrangement
                .windows
                .iter()
                .filter(|&(_, window)| selected.is_none_or(|ids| ids.contains(&window.id)))
                .filter_map(|(profile, window)| {
                    let slot = profiles.slots.get(&(owner, profile.clone()))?.clone();
                    let external = profiles.arrangement.external.get(&window.id).cloned();
                    Some((*window, slot, external))
                })
                .collect()
        };
        let registered = slots.len();
        let reads: FuturesUnordered<_> = slots
            .into_iter()
            .map(|(window, slot, external)| async move {
                let locked = slot.lock().await;
                let opened = locked.as_ref()?;
                if opened.generation != generation {
                    return None;
                }
                opened.driver.first_page(&opened.context)?;
                let provider = external.and_then(|external| {
                    opened
                        .provider
                        .as_ref()
                        .map(|provider| (provider.client.clone(), external))
                });
                drop(locked);
                Some(Target {
                    window,
                    slot,
                    provider,
                })
            })
            .collect();
        let mut targets: Vec<_> = reads.filter_map(|item| async move { item }).collect().await;
        targets.sort_unstable_by_key(|target| target.window.id);
        if layout.descending {
            targets.reverse();
        }
        (targets, registered)
    }

    async fn place(
        &self,
        target: Target,
        generation: u64,
        revision: Option<u64>,
        bounds: Bounds,
        measure: bool,
    ) -> Option<Bounds> {
        let slot = target.slot.lock().await;
        let opened = slot.as_ref()?;
        if opened.generation != generation || !self.current(generation, revision) {
            return None;
        }
        opened.set_bounds(bounds, measure).await
    }

    async fn arrange_local(
        &self,
        targets: Vec<Target>,
        registered: usize,
        generation: u64,
        revision: Option<u64>,
        mode: Mode,
        layout: Layout,
    ) -> usize {
        if mode != Mode::Box {
            return stream::iter(targets.into_iter().enumerate())
                .map(|(index, target)| {
                    self.place(
                        target,
                        generation,
                        revision,
                        layout.fixed(mode, registered, index),
                        false,
                    )
                })
                .buffer_unordered(WINDOW_PARALLELISM)
                .filter_map(|placed| async move { placed })
                .count()
                .await;
        }
        let mut grid = Grid::new(layout);
        for target in targets {
            if !self.current(generation, revision) {
                break;
            }
            if let Some(actual) = self
                .place(target, generation, revision, grid.next, true)
                .await
            {
                grid.advance(actual);
            }
        }
        grid.placed
    }
}

struct Grid {
    layout: Layout,
    next: Bounds,
    row_height: i64,
    placed: usize,
}

impl Grid {
    fn new(layout: Layout) -> Self {
        Self {
            layout,
            next: layout.origin,
            row_height: 0,
            placed: 0,
        }
    }

    fn advance(&mut self, actual: Bounds) {
        self.placed += 1;
        self.row_height = self.row_height.max(actual.height);
        if self.placed.is_multiple_of(self.layout.columns) {
            self.next.left = self.layout.origin.left;
            self.next.top += self.row_height + self.layout.spacing_y;
            self.row_height = 0;
        } else {
            self.next.left += actual.width + self.layout.spacing_x;
        }
    }
}

pub(crate) async fn arrange(workspace: &Workspace, input: &Value) -> Reply {
    let Some(mode) = Mode::parse(&input["mode"]) else {
        return Reply::error(400, "不支持的窗口排列方式");
    };
    let selected = match input.get("ids") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => match Vec::<i64>::deserialize(value) {
            Ok(ids) => ids,
            Err(_) => return Reply::error(400, "账号窗口编号无效"),
        },
    };
    let generation = match workspace.session_generation() {
        Ok(generation) => generation,
        Err(_) => return arranged_reply(mode, 0, false),
    };
    let layout = Layout::read(input, false);
    let pool = &workspace.browsers;
    let _arranging = pool.arranging.lock().await;
    if !pool.active(workspace, generation) {
        return session_changed();
    }
    if selected.is_empty() {
        let (targets, _) = pool.targets(generation, None, layout).await;
        if let Some((client, external)) = managed_external(&targets)
            && let Ok(endpoint) = bitbrowser::browser_endpoint(workspace, generation).await
            && pool.active(workspace, generation)
        {
            let result = provider_reply(&endpoint, client, external, mode, layout).await;
            return workspace.current_reply(generation, result);
        }
        return workspace.current_reply(generation, arranged_reply(mode, 0, false));
    }
    let mut external = pool.selected_external(generation, &selected);
    if external.is_empty() {
        let catalog = workspace
            .send(
                "/api/manager/getGroupList",
                &json!({}),
                Duration::from_secs(5),
                Some(generation),
            )
            .await;
        if catalog.code == 200 {
            pool.remember_external_windows(generation, &catalog.data);
            external = pool.selected_external(generation, &selected);
        }
    }
    if !external.is_empty()
        && let Ok(endpoint) = bitbrowser::browser_endpoint(workspace, generation).await
        && pool.active(workspace, generation)
    {
        let result = provider_reply(&endpoint, &workspace.client, external, mode, layout).await;
        return workspace.current_reply(generation, result);
    }
    if !pool.active(workspace, generation) {
        return session_changed();
    }
    let selected = selected.into_iter().collect();
    let (targets, registered) = pool.targets(generation, Some(&selected), layout).await;
    let arranged = pool
        .arrange_local(targets, registered, generation, None, mode, layout)
        .await;
    workspace.current_reply(generation, arranged_reply(mode, arranged, false))
}

fn managed_external(targets: &[Target]) -> Option<(&Client, Vec<External>)> {
    let (client, _) = targets.iter().find_map(|item| item.provider.as_ref())?;
    let external = targets
        .iter()
        .filter_map(|item| item.provider.as_ref().map(|(_, external)| external.clone()))
        .collect();
    Some((client, external))
}

async fn provider_reply(
    endpoint: &bitbrowser::Endpoint,
    client: &Client,
    external: Vec<External>,
    mode: Mode,
    layout: Layout,
) -> Reply {
    match arrange_provider(endpoint, client, external, mode, layout).await {
        Ok(arranged) => arranged_reply(mode, arranged, true),
        Err(message) => Reply::error(502, format!("比特浏览器窗口排列失败：{message}")),
    }
}

fn arranged_reply(mode: Mode, count: usize, provider: bool) -> Reply {
    let mut result = json!({"mode":mode.name(),"arranged":count});
    if provider {
        result["provider"] = json!("bitbrowser");
    }
    Reply::data(result)
}

async fn arrange_provider(
    endpoint: &bitbrowser::Endpoint,
    client: &Client,
    mut external: Vec<External>,
    mode: Mode,
    layout: Layout,
) -> Result<usize, String> {
    let compare = |left: &External, right: &External| {
        let left = left.window;
        let right = right.window;
        let order = if left.seq != right.seq && left.seq > 0 && right.seq > 0 {
            left.seq.cmp(&right.seq)
        } else {
            left.id.cmp(&right.id)
        };
        if layout.descending {
            order.reverse()
        } else {
            order
        }
    };
    if external.iter().any(|item| item.window.seq > 0)
        && external.iter().any(|item| item.window.seq <= 0)
    {
        // The original comparison can form a cycle when only some windows have a sequence.
        for index in 1..external.len() {
            let mut current = index;
            while current > 0 && compare(&external[current], &external[current - 1]).is_lt() {
                external.swap(current, current - 1);
                current -= 1;
            }
        }
    } else {
        external.sort_unstable_by(compare);
    }
    let (path, payload, selected_count) = if mode == Mode::Flexable {
        let seqs: Vec<_> = external
            .iter()
            .map(|item| item.window.seq)
            .filter(|seq| *seq > 0)
            .collect();
        if seqs.is_empty() {
            return Ok(0);
        }
        (
            "/windowbounds/flexable",
            json!({"seqlist":seqs,"orderBy":if layout.descending {"desc"} else {"asc"}}),
            seqs.len(),
        )
    } else {
        let ids: Vec<_> = external.iter().map(|item| &item.id).collect();
        let size = if mode == Mode::Diagonal {
            layout.fixed(mode, 1, 0)
        } else {
            layout.origin
        };
        (
            "/windowbounds",
            json!({
                "type":mode.name(),"ids":ids,"startX":layout.origin.left,"startY":layout.origin.top,
                "width":size.width,"height":size.height,"col":layout.columns,
                "spaceX":layout.spacing_x,"spaceY":layout.spacing_y,"offsetX":layout.offset_x,"offsetY":layout.offset_y,
                "orderBy":if layout.descending { "desc" } else { "asc" }
            }),
            ids.len(),
        )
    };
    let receipt = endpoint
        .post(client, path, &payload, bitbrowser::TIMEOUT)
        .await?;
    Ok(receipt["arranged"]
        .as_u64()
        .map_or(selected_count, |count| {
            count.min(selected_count as u64) as usize
        }))
}

impl Opened {
    async fn window_cdp(&self, page: &str) -> Option<String> {
        let result = self
            .driver
            .call(
                &self.context,
                "newCDPSession",
                json!({"page":{"guid":page}}),
                CDP_TIMEOUT,
            )
            .await
            .ok()?;
        Some(guid(&result, "session").ok()?.into())
    }

    async fn set_bounds(&self, requested: Bounds, measure: bool) -> Option<Bounds> {
        let page = self.driver.first_page(&self.context)?;
        // An open window still occupies its requested grid slot if setting its bounds fails.
        let Some(session) = self.window_cdp(&page).await else {
            return Some(requested);
        };
        let result = async {
            let current = cdp(
                &self.driver,
                &session,
                "Browser.getWindowForTarget",
                json!({}),
            )
            .await?;
            let window_id = current["windowId"].as_i64()?;
            if current["bounds"]["windowState"]
                .as_str()
                .is_some_and(|state| !state.is_empty() && state != "normal")
            {
                cdp(
                    &self.driver,
                    &session,
                    "Browser.setWindowBounds",
                    json!({
                        "windowId":window_id,"bounds":{"windowState":"normal"}
                    }),
                )
                .await?;
            }
            cdp(
                &self.driver,
                &session,
                "Browser.setWindowBounds",
                json!({
                    "windowId":window_id,"bounds":requested
                }),
            )
            .await?;
            if measure
                && let Some(result) = cdp(
                    &self.driver,
                    &session,
                    "Browser.getWindowBounds",
                    json!({"windowId":window_id}),
                )
                .await
                && let (Some(width), Some(height)) = (
                    result["bounds"]["width"].as_i64(),
                    result["bounds"]["height"].as_i64(),
                )
                && width > 0
                && height > 0
            {
                return Some(Bounds {
                    width,
                    height,
                    ..requested
                });
            }
            Some(requested)
        }
        .await;
        let _ = self
            .driver
            .call(&session, "detach", json!({}), CDP_TIMEOUT)
            .await;
        Some(result.unwrap_or(requested))
    }
}

async fn cdp(driver: &Driver, session: &str, method: &str, params: Value) -> Option<Value> {
    let mut reply = driver
        .call(
            session,
            "send",
            json!({"method":method,"params":params}),
            CDP_TIMEOUT,
        )
        .await
        .ok()?;
    Some(reply["result"].take())
}

#[cfg(test)]
mod tests;
