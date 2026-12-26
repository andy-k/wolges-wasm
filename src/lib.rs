// Copyright (C) 2020-2026 Andy Kurnia.

// the stable exports, the ones a caller builds on: version, precache_kwg,
// precache_kbwg, precache_klv, precache_kblv2, evict_kwg, evict_klv, analyze,
// play_score, hooks, infer, infer_free, infer_export, infer_import, sim_new,
// sim_step, sim_add, sim_remove, sim_pause, sim_resume, sim_set, sim_free,
// threats_new, threats_step, threats_free, endgame_new, endgame_step,
// endgame_add, endgame_remove, endgame_pause, endgame_resume, endgame_free,
// build_kbwg. Each keeps its name, its meaning, and its json keys. A request
// gives every field, but sim_set's may leave any out to keep it; an answer
// only gains keys. A new meaning takes a new name, and an old one goes only in
// a commit that says it removes it. The build identity is version(), never a
// field. Every other export is free to change.

use rand::prelude::*;
use wasm_bindgen::prelude::*;

use wolges::*;

#[cfg(test)]
mod library_toys;
mod shortlist;

macro_rules! console_log {
    ($($t:tt)*) => (web_sys::console::log_1(&format_args!($($t)*).to_string().into()))
}

macro_rules! return_js_error {
    ($error: expr) => {
        return Err($error.into());
    };
}

// every word graph is kept in kbwg's layout, which holds any graph a kwg does
// as well as the larger ones only a kbwg can. So the move generator, with all
// that is generic over the node, is built once, not once a layout. A kwg is
// read from the caller's bytes a piece at a time, each node put in kbwg's
// layout as it comes (kwg::Kwg::from_reader), so a load holds one copy of it
// in the wasm's memory, not two; a leave table likewise
// (klv::Klv::from_reader).
type Kwg = kwg::Kwg<kwg::Node24>;
type Klv = klv::Klv<kwg::Node24>;

// the commits this wasm was built from: wolges-wasm's, then wolges's, each
// with the target, as their build.rs files stamp them
#[wasm_bindgen]
pub fn version() -> String {
    format!(
        "wolges-wasm {} wolges {}",
        env!("WOLGES_WASM_VERSION"),
        wolges::VERSION
    )
}

// a step's prune_z for a sim with no iteration budget, after its iterations so
// far: wolges's move_picker::stitched_z, whose paper is cited there, keeping
// the chance the sim ever retires its best candidate behind a given other one
// to at most alpha however long it runs. Iterations a whole number of at least
// 1 and below 2^64, alpha above 0 and below 1
#[wasm_bindgen]
pub fn stitched_z(iterations: f64, alpha: f64) -> Result<f64, JsValue> {
    Ok(do_stitched_z(iterations, alpha)?)
}

fn do_stitched_z(iterations: f64, alpha: f64) -> Result<f64, String> {
    if !(iterations >= 1.0 && iterations < u64::MAX as f64 && iterations.fract() == 0.0) {
        return Err(format!(
            "iterations: a whole number of at least 1 and below 2^64, found {iterations}"
        ));
    }
    if !(alpha > 0.0 && alpha < 1.0) {
        return Err(format!("alpha: above 0 and below 1, found {alpha}"));
    }
    Ok(move_picker::stitched_z(iterations as u64, alpha))
}

#[wasm_bindgen(start)]
pub fn do_this_on_startup() -> Result<(), JsValue> {
    std::panic::set_hook(Box::new(console_error_panic_hook::hook));
    CACHED_KLV.write().unwrap().insert(
        "noleave".into(),
        CachedKlv::new(Klv::empty().map_err(wolges_err)?)?.into(),
    );
    // each game is made once: its WordSmog form is its CrosswordGame one made
    // jumbled (GameConfig::jumbled). So each alphabet and board is built once.
    for (classic, jumbled, make) in [
        (
            "CrosswordGame",
            "WordSmog",
            game_config::make_english_game_config as fn() -> game_config::GameConfig,
        ),
        (
            "CrosswordGameSuper",
            "WordSmogSuper",
            game_config::make_super_english_game_config,
        ),
        (
            "CrosswordGame/catalan",
            "WordSmog/catalan",
            game_config::make_catalan_game_config,
        ),
        (
            "CrosswordGameSuper/catalan",
            "WordSmogSuper/catalan",
            game_config::make_super_catalan_game_config,
        ),
        (
            "CrosswordGame/dutch",
            "WordSmog/dutch",
            game_config::make_dutch_game_config,
        ),
        (
            "CrosswordGame/french",
            "WordSmog/french",
            game_config::make_french_game_config,
        ),
        (
            "CrosswordGame/german",
            "WordSmog/german",
            game_config::make_german_game_config,
        ),
        (
            "CrosswordGameSuper/german",
            "WordSmogSuper/german",
            game_config::make_super_german_game_config,
        ),
        (
            "CrosswordGame/italian",
            "WordSmog/italian",
            game_config::make_italian_game_config,
        ),
        (
            "CrosswordGame/norwegian",
            "WordSmog/norwegian",
            game_config::make_norwegian_game_config,
        ),
        (
            "CrosswordGame/polish",
            "WordSmog/polish",
            game_config::make_polish_game_config,
        ),
        (
            "CrosswordGame/slovene",
            "WordSmog/slovene",
            game_config::make_slovene_game_config,
        ),
        (
            "CrosswordGame/spanish",
            "WordSmog/spanish",
            game_config::make_spanish_game_config,
        ),
        (
            "CrosswordGame/swedish",
            "WordSmog/swedish",
            game_config::make_swedish_game_config,
        ),
    ] {
        let gc = make();
        let jumbled_gc = gc.jumbled();
        // each operation a request runs is checked here, once, so no request
        // checks it again
        for game_config in [&gc, &jumbled_gc] {
            for op in [
                game_config::Op::Generation,
                game_config::Op::Inference,
                game_config::Op::Sim,
                game_config::Op::Endgame,
            ] {
                game_config.supports(op).map_err(wolges_err)?;
            }
        }
        let mut cached = CACHED_GAME_CONFIG.write().unwrap();
        cached.insert(classic.into(), CachedRules::new(gc)?.into());
        cached.insert(jumbled.into(), CachedRules::new(jumbled_gc)?.into());
    }
    Ok(())
}

fn err_to_str<T: std::fmt::Display>(x: T) -> String {
    x.to_string()
}

// a wolges error as its message, which Debug would quote; memory it was
// refused, by the allocator or by a cap, is out_of_memory
fn wolges_err(err: wolges::error::BoxAnyError) -> String {
    if err.is::<std::collections::TryReserveError>() || err.is::<endgame::Refused>() {
        return OUT_OF_MEMORY.into();
    }
    err.to_string()
}

// tile numbering follows alphabet order (not necessarily unicode order).
// rack: array of numbers. 0 for blank, 1 for A.
// board: 2D array of numbers. 0 for empty, 1 for A, -1 for blank-as-A.
// count: maximum number of moves returned.
// (note: equal moves are not stably sorted;
//  different counts may tie-break the last move differently.)
// lexicon: kwg.
// leave: klv.
// rules: hardcoded on startup.
// exchanges: how many exchanges the rack's player has made, so rules with a
//  cap offer none past it.
#[derive(serde::Deserialize)]
struct AnalyzeRequest {
    rack: Vec<u8>,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    #[serde(rename = "count")]
    max_gen: usize,
    lexicon: String,
    leave: String,
    rules: String,
    exchanges: i16,
    pass_as_candidate: bool, // PassPolicy::AsACandidate, else OnlyWhenForced
}

#[derive(serde::Deserialize)]
struct ScoreRequest {
    rack: Vec<u8>,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    leave: String,
    rules: String,
    plays: Vec<kibitzer::JsonPlay>,
}

pub enum ScoredPlay {
    Error {
        error: String,
    },
    Scored {
        canonical: bool,
        valid: bool,
        invalid_words: Vec<Vec<u8>>,
        json_play_with_equity: kibitzer::JsonPlayWithEquity,
    },
}

// a cached word graph with its largest tile, found once as it loads, so that
// checking it against a request's rules is one comparison instead of a read of
// every node (kwg::Kwg::fits_alphabet) on every request.
struct CachedKwg {
    kwg: std::sync::Arc<Kwg>,
    max_tile: Option<u8>,
}

impl CachedKwg {
    fn new(graph: Kwg) -> Self {
        let max_tile = graph.0.iter().map(kwg::Node::tile).max();
        Self {
            kwg: std::sync::Arc::new(graph),
            max_tile,
        }
    }

    // kwg::Kwg::fits_alphabet's answer, from the tile found at load
    fn fits_alphabet(&self, alphabet_len: u8) -> bool {
        self.max_tile.is_none_or(|tile| tile < alphabet_len)
    }
}

// the most a leave may be worth either way, in thousandths of a point: half of
// what an equity holds, the other half left for a play's score, which no rules
// here can outgrow (the test below checks each). A leave table with a value
// past it is refused as it loads, so no request needs to check its values.
const LEAVE_LIMIT: i32 = i32::MAX / 2;

// a cached leave table with its largest tile, found once as it loads, so that
// checking it against a request's rules is one comparison, as for a word
// graph.
struct CachedKlv {
    klv: Klv,
    max_tile: Option<u8>,
}

impl CachedKlv {
    fn new(table: Klv) -> Result<Self, JsValue> {
        let (min_leave, max_leave) = table.leave_range();
        let (min_leave, max_leave) = (min_leave.raw(), max_leave.raw());
        if min_leave < -LEAVE_LIMIT || max_leave > LEAVE_LIMIT {
            return_js_error!(format!(
                "leave: has values from {min_leave} to {max_leave} thousandths of a point, past {LEAVE_LIMIT} either way"
            ));
        }
        Ok(Self {
            max_tile: table.max_tile(),
            klv: table,
        })
    }

    // klv::Klv::fits_alphabet's answer, from the tile found at load
    fn fits_alphabet(&self, alphabet_len: u8) -> bool {
        self.max_tile.is_none_or(|tile| tile < alphabet_len)
    }
}

type WasmCache<T> = std::sync::RwLock<fash::MyHashMap<String, std::sync::Arc<T>>>;

static CACHED_KWG: std::sync::LazyLock<WasmCache<CachedKwg>> =
    std::sync::LazyLock::new(Default::default);
static CACHED_KLV: std::sync::LazyLock<WasmCache<CachedKlv>> =
    std::sync::LazyLock::new(Default::default);
// the move generator every request makes its moves with
type Movegen = movegen::KurniaMoveGenerator<u32, false, false>;

// a cached game config with its move generators: one is made the first time
// a request needs one while none is free, and lent to it (CachedRules::lend),
// so no request makes its own, and given back when the request is done; the
// table of no leaves, made once, for walks that read none; and the buffers of
// the analyze requests done, for the next ones (AnalyzeRoom, PlayScoreRoom),
// and the buffers answers are written in (try_json_kept)
struct CachedRules {
    game_config: game_config::GameConfig,
    movegens: std::sync::Mutex<Vec<Movegen>>,
    no_leaves: Klv,
    analyze_rooms: std::sync::Mutex<Vec<AnalyzeRoom>>,
    play_score_rooms: std::sync::Mutex<Vec<PlayScoreRoom>>,
    answers: std::sync::Mutex<Vec<Vec<u8>>>,
    threats_rooms: std::sync::Mutex<Vec<ThreatsRoom>>,
}

impl std::ops::Deref for CachedRules {
    type Target = game_config::GameConfig;

    fn deref(&self) -> &game_config::GameConfig {
        &self.game_config
    }
}

impl CachedRules {
    fn new(game_config: game_config::GameConfig) -> Result<Self, String> {
        Ok(Self {
            game_config,
            movegens: Default::default(),
            no_leaves: Klv::empty().map_err(wolges_err)?,
            analyze_rooms: Default::default(),
            play_score_rooms: Default::default(),
            answers: Default::default(),
            threats_rooms: Default::default(),
        })
    }

    // a free generator, reset for any word graph (each request may name
    // another), or one made if none is free
    fn lend(&self) -> Result<Lent<&Self>, String> {
        let free = self.movegens.lock().map_err(err_to_str)?.pop();
        let movegen = match free {
            Some(mut movegen) => {
                movegen.reset_for_another_kwg();
                movegen
            }
            None => Movegen::try_new(&self.game_config).map_err(wolges_err)?,
        };
        Ok(Lent {
            rules: self,
            movegen: Some(movegen),
        })
    }

    // a generator of its own for what outlives a request (a threats question,
    // a sim, an endgame), the free one if any (so that no second is made while
    // it sits idle), let go with what takes it: one such grows its generator's
    // buffers as far as it walks, and the rules keep none so grown
    fn own_generator(&self) -> Result<Movegen, String> {
        let free = self.movegens.lock().map_err(err_to_str)?.pop();
        match free {
            Some(mut movegen) => {
                movegen.reset_for_another_kwg();
                Ok(movegen)
            }
            None => Movegen::try_new(&self.game_config).map_err(wolges_err),
        }
    }

    // own_generator's, one made within memory (none: no limit): none where it
    // has no room
    fn own_generator_within(
        &self,
        memory: Option<endgame::MemoryLimit>,
    ) -> Result<Option<Movegen>, String> {
        let free = self.movegens.lock().map_err(err_to_str)?.pop();
        match free {
            Some(mut movegen) => {
                movegen.reset_for_another_kwg();
                Ok(Some(movegen))
            }
            None => Movegen::try_new_within(&self.game_config, memory).map_err(wolges_err),
        }
    }

    // a generator lent and taken (Lent::take) given back, free for the next
    // request; it is kept only when no other is free, as a page's requests
    // come one at a time, so that the rules hold one free generator's memory
    // at most (one they have no room to keep is let go)
    fn give_back(&self, movegen: Movegen) {
        if let Ok(mut free) = self.movegens.lock()
            && free.is_empty()
            && free.try_reserve(1).is_ok()
        {
            free.push(movegen);
        }
    }
}

// a room let go kept by its rules only when they keep none: a page's requests
// come one at a time, so one room is all the next takes, and the memory kept
// is one room's (a second question's room, alive at once, is let go)
fn keep_room<T>(rooms: &std::sync::Mutex<Vec<T>>, room: T) {
    if let Ok(mut rooms) = rooms.lock()
        && rooms.is_empty()
        && rooms.try_reserve(1).is_ok()
    {
        rooms.push(room);
    }
}

// a room a request takes from where its rules keep them (one made if none is
// there), given back as the request lets it go
struct Taken<'r, T> {
    rooms: &'r std::sync::Mutex<Vec<T>>,
    room: Option<T>,
}

impl<'r, T: Default> Taken<'r, T> {
    fn from(rooms: &'r std::sync::Mutex<Vec<T>>) -> Result<Self, String> {
        let room = rooms.lock().map_err(err_to_str)?.pop().unwrap_or_default();
        Ok(Self {
            rooms,
            room: Some(room),
        })
    }
}

impl<T> std::ops::Deref for Taken<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        let Some(room) = &self.room else {
            unreachable!("a taken room is held till it is let go");
        };
        room
    }
}

impl<T> std::ops::DerefMut for Taken<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        let Some(room) = &mut self.room else {
            unreachable!("a taken room is held till it is let go");
        };
        room
    }
}

// a room the rules have no room to keep is let go
impl<T> Drop for Taken<'_, T> {
    fn drop(&mut self) {
        if let Some(room) = self.room.take() {
            keep_room(self.rooms, room);
        }
    }
}

// what analyze grows, kept by its rules for the next analyze there: the
// position as read, and for a jumbled game the plays seen, each as its
// equity, placement, score, and tiles in tile order, with its scratch
struct AnalyzeRoom {
    kibitzer: kibitzer::Kibitzer,
    seen: Interned,
    key: Vec<u8>,
}

impl Default for AnalyzeRoom {
    fn default() -> Self {
        Self {
            kibitzer: kibitzer::Kibitzer::new(),
            seen: Default::default(),
            key: Vec::new(),
        }
    }
}

// what scoring plays grows, kept by its rules for the next request there: the
// game state (made the first time, of these rules), the position as read, and
// the scorer
struct PlayScoreRoom {
    game_state: Option<game_state::GameState>,
    kibitzer: kibitzer::Kibitzer,
    ps: play_scorer::PlayScorer,
    words: Vec<u8>,
    word_ends: Vec<usize>,
}

impl Default for PlayScoreRoom {
    fn default() -> Self {
        Self {
            game_state: None,
            kibitzer: kibitzer::Kibitzer::new(),
            ps: play_scorer::PlayScorer::new(),
            words: Vec::new(),
            word_ends: Vec::new(),
        }
    }
}

// a generator lent to a request, given back to the rules (held by reference
// or shared) as the request lets it go
struct Lent<R: std::ops::Deref<Target = CachedRules>> {
    rules: R,
    movegen: Option<Movegen>,
}

impl<R: std::ops::Deref<Target = CachedRules>> std::ops::Deref for Lent<R> {
    type Target = Movegen;

    fn deref(&self) -> &Movegen {
        let Some(movegen) = &self.movegen else {
            unreachable!("a lent generator is held till it is given back");
        };
        movegen
    }
}

impl<R: std::ops::Deref<Target = CachedRules>> std::ops::DerefMut for Lent<R> {
    fn deref_mut(&mut self) -> &mut Movegen {
        let Some(movegen) = &mut self.movegen else {
            unreachable!("a lent generator is held till it is given back");
        };
        movegen
    }
}

impl<R: std::ops::Deref<Target = CachedRules>> Drop for Lent<R> {
    fn drop(&mut self) {
        if let Some(movegen) = self.movegen.take() {
            self.rules.give_back(movegen);
        }
    }
}

static CACHED_GAME_CONFIG: std::sync::LazyLock<WasmCache<CachedRules>> =
    std::sync::LazyLock::new(Default::default);

macro_rules! get_wasm_cache {
    ($cache: expr, $key: expr, $err: expr) => {
        $cache
            .read()
            .map_err(err_to_str)?
            .get($key)
            .ok_or($err)?
            .clone()
    };
}

macro_rules! use_wasm_cache {
    ($var: ident, $cache: expr, $key: expr) => {
        let $var = get_wasm_cache!($cache, $key, concat!("missing ", stringify!($var)));
    };
}

thread_local! {
    static RNG: std::cell::RefCell<Box<dyn rand::Rng>> = std::cell::RefCell::new(Box::new(
        rand::rngs::ChaCha20Rng::try_from_rng(&mut rand::rngs::SysRng).unwrap(),
    ));
}

// a JS byte array read into wolges's readers a piece at a time, so that a file
// is never copied whole into the wasm's memory beside the table it makes
fn js_pieces(bytes: &js_sys::Uint8Array) -> impl FnMut(usize, &mut [u8]) + '_ {
    |at, piece| {
        bytes
            .subarray(at as u32, (at + piece.len()) as u32)
            .copy_to(piece)
    }
}

// the bytes a precache call is given, a Uint8Array; anything else is an error
// thrown before a byte is read
fn js_bytes(value: JsValue) -> Result<js_sys::Uint8Array, JsValue> {
    value
        .dyn_into::<js_sys::Uint8Array>()
        .map_err(|_| JsValue::from_str("not a Uint8Array"))
}

#[wasm_bindgen]
pub fn precache_kwg(
    key: String,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] value: JsValue,
) -> Result<(), JsValue> {
    let value = js_bytes(value)?;
    let graph = Kwg::from_reader::<kwg::Node22>(value.length() as usize, js_pieces(&value))
        .map_err(wolges_err)?;
    forget_late_kwg(&key)?;
    CACHED_KWG
        .write()
        .map_err(err_to_str)?
        .insert(key, CachedKwg::new(graph).into());
    Ok(())
}

#[wasm_bindgen]
pub fn precache_kbwg(
    key: String,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] value: JsValue,
) -> Result<(), JsValue> {
    let value = js_bytes(value)?;
    let graph = Kwg::from_reader::<kwg::Node24>(value.length() as usize, js_pieces(&value))
        .map_err(wolges_err)?;
    forget_late_kwg(&key)?;
    CACHED_KWG
        .write()
        .map_err(err_to_str)?
        .insert(key, CachedKwg::new(graph).into());
    Ok(())
}

#[wasm_bindgen]
pub fn precache_klv(
    key: String,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] value: JsValue,
) -> Result<(), JsValue> {
    let value = js_bytes(value)?;
    let table = CachedKlv::new(
        Klv::from_reader::<kwg::Node22>(value.length() as usize, js_pieces(&value))
            .map_err(wolges_err)?,
    )?;
    Ok(cache_klv(key, table)?)
}

// a leave table whose graph is already in kbwg's layout (a kblv2), taken as it
// is, as precache_kbwg takes a kbwg
#[wasm_bindgen]
pub fn precache_kblv2(
    key: String,
    #[wasm_bindgen(unchecked_param_type = "Uint8Array")] value: JsValue,
) -> Result<(), JsValue> {
    let value = js_bytes(value)?;
    let table = CachedKlv::new(
        Klv::from_reader::<kwg::Node24>(value.length() as usize, js_pieces(&value))
            .map_err(wolges_err)?,
    )?;
    Ok(cache_klv(key, table)?)
}

// a leave table cached under its name, in place of any before it, and the
// inference tables made from that one forgotten
fn cache_klv(key: String, table: CachedKlv) -> Result<(), String> {
    forget_infer_tables(&key)?;
    CACHED_KLV
        .write()
        .map_err(err_to_str)?
        .insert(key, table.into());
    Ok(())
}

// Forget a cached word graph. Callers that load lexicons on demand need a way
// to give the memory back; without one, a long-lived instance keeps every
// lexicon it has ever been asked for. Returns whether the key was there.
//
// A call already in flight is unaffected: get_wasm_cache! clones the Arc
// before doing any work, so this drops the name; the memory goes back to the
// allocator when the last user (a live sim among them) is done with it. A
// later call naming an evicted key gets the usual "missing kwg", which is the
// point -- the failure is loud.
#[wasm_bindgen]
pub fn evict_kwg(key: String) -> Result<bool, JsValue> {
    forget_late_kwg(&key)?;
    Ok(CACHED_KWG
        .write()
        .map_err(err_to_str)?
        .remove(&key)
        .is_some())
}

// Same, for a leave-value table. See evict_kwg.
#[wasm_bindgen]
pub fn evict_klv(key: String) -> Result<bool, JsValue> {
    forget_infer_tables(&key)?;
    Ok(CACHED_KLV
        .write()
        .map_err(err_to_str)?
        .remove(&key)
        .is_some())
}

#[wasm_bindgen]
pub fn analyze(req_str: String) -> Result<String, JsValue> {
    let req = serde_json::from_str::<AnalyzeRequest>(&req_str).map_err(err_to_str)?;

    use_wasm_cache!(kwg, CACHED_KWG, &req.lexicon);

    Ok(do_analyze(req, &kwg)?)
}

fn do_analyze(req: AnalyzeRequest, kwg: &CachedKwg) -> Result<String, String> {
    use_wasm_cache!(klv, CACHED_KLV, &req.leave);
    use_wasm_cache!(game_config, CACHED_GAME_CONFIG, &req.rules);

    if req.exchanges < 0 {
        return_js_error!(format!("exchanges: must be >= 0, found {}", req.exchanges));
    }
    if !kwg.fits_alphabet(game_config.alphabet().len()) {
        return_js_error!(format!(
            "lexicon: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }
    if !klv.fits_alphabet(game_config.alphabet().len()) {
        return_js_error!(format!(
            "leave: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }

    let mut taken = Taken::<AnalyzeRoom>::from(&game_config.analyze_rooms)?;
    let room = &mut *taken;
    let kibitzer = &mut room.kibitzer;
    kibitzer
        .prepare(&game_config, &req.rack, &req.board_tiles)
        .map_err(wolges_err)?;

    let mut move_generator = game_config.lend()?;
    let vocab_view = movegen::Vocab::bare(&kwg.kwg);
    let board_snapshot =
        &movegen::BoardSnapshot::new(&kibitzer.board_tiles, &game_config, &vocab_view, &klv.klv);

    let mut refused = false;
    {
        let (seen_moves, key) = (&mut room.seen, &mut room.key);
        seen_moves.clear();
        // a play seen is one of the same equity, placement, score, and tiles
        let mut dedup = |equity: equity::Equity, play: &movegen::Play| match play {
            movegen::Play::Exchange { .. } => true,
            movegen::Play::Place {
                down,
                lane,
                idx,
                word,
                score,
            } => {
                key.clear();
                key.extend_from_slice(&equity.raw().to_le_bytes());
                key.extend([*down as u8, *lane as u8, *idx as u8]);
                key.extend_from_slice(&score.raw().to_le_bytes());
                let tiles = key.len();
                key.extend_from_slice(word);
                key[tiles..].sort_unstable();
                match seen_moves.add(key) {
                    Some((_, new)) => new,
                    None => {
                        refused = true;
                        false
                    }
                }
            }
        };
        move_generator
            .gen_moves_filtered_lean_walked::<movegen::OncePerScore, _, _>(
                &movegen::GenMovesParams {
                    board_snapshot,
                    rack: &req.rack,
                    max_gen: req.max_gen,
                    num_exchanges_by_this_player: req.exchanges,
                    pass_policy: if req.pass_as_candidate {
                        movegen::PassPolicy::AsACandidate
                    } else {
                        movegen::PassPolicy::OnlyWhenForced
                    },
                    dynamic_leaves: None,
                },
                movegen::PlacePredicate::AcceptAll,
                klv::AdjustLeave::Identity,
                match game_config.game_rules() {
                    game_config::GameRules::Classic | game_config::GameRules::Woadwage => {
                        movegen::EquityPredicate::AcceptAll
                    }
                    game_config::GameRules::Jumbled | game_config::GameRules::JumbledWoadwage => {
                        movegen::EquityPredicate::Dyn(&mut dedup)
                    }
                },
            )
            .map_err(wolges_err)?;
    }
    let plays = &move_generator.plays;

    if false {
        console_log!("found {} moves", plays.len());
        for play in plays.iter() {
            console_log!(
                "{} {}",
                play.equity,
                play.play.fmt(board_snapshot).map_err(wolges_err)?
            );
        }
    }

    if refused || move_generator.out_of_memory() {
        return_js_error!(OUT_OF_MEMORY.to_string());
    }

    match try_json_kept(&game_config, &ValuedPlaysJson(plays))? {
        Some(json) => Ok(json),
        None => Err(OUT_OF_MEMORY.into()),
    }
}

// valued plays as a list of kibitzer::JsonPlayWithEquity writes them, each
// written from where it is held
struct ValuedPlaysJson<'a>(&'a [movegen::ValuedMove]);

impl serde::Serialize for ValuedPlaysJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(kibitzer::JsonPlayRefWithEquity::from))
    }
}

#[wasm_bindgen]
pub fn play_score(req_str: String) -> Result<String, JsValue> {
    let req = serde_json::from_str::<ScoreRequest>(&req_str).map_err(err_to_str)?;

    use_wasm_cache!(kwg, CACHED_KWG, &req.lexicon);

    do_play_score(req, &kwg)
}

fn do_play_score(req: ScoreRequest, kwg: &CachedKwg) -> Result<String, JsValue> {
    use_wasm_cache!(klv, CACHED_KLV, &req.leave);
    use_wasm_cache!(game_config, CACHED_GAME_CONFIG, &req.rules);

    if !kwg.fits_alphabet(game_config.alphabet().len()) {
        return_js_error!(format!(
            "lexicon: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }
    if !klv.fits_alphabet(game_config.alphabet().len()) {
        return_js_error!(format!(
            "leave: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }

    let mut taken = Taken::<PlayScoreRoom>::from(&game_config.play_score_rooms)?;
    let room = &mut *taken;
    // a kept game state reset is as a new one is made
    let game_state =
        (room.game_state).get_or_insert_with(|| game_state::GameState::new(&game_config));
    game_state.reset();
    let kibitzer = &mut room.kibitzer;
    kibitzer
        .prepare(&game_config, &req.rack, &req.board_tiles)
        .map_err(wolges_err)?;
    game_state
        .board_tiles
        .copy_from_slice(&kibitzer.board_tiles);
    let mut num_unseen_tiles = kibitzer
        .available_tally
        .iter()
        .map(|&x| x as usize)
        .sum::<usize>();
    let mut unseen_tiles = (0u8..)
        .zip(kibitzer.available_tally.iter())
        .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize));
    for i in 1..game_config.num_players() as usize {
        let len_this_rack = std::cmp::min(num_unseen_tiles, game_config.rack_size() as usize);
        let rack = &mut game_state.players[i].rack;
        rack.clear();
        rack.reserve(len_this_rack);
        for _ in 0..len_this_rack {
            rack.push(unseen_tiles.next().unwrap());
        }
        num_unseen_tiles -= len_this_rack;
    }
    game_state.bag.set_from_iter(unseen_tiles);
    game_state.players[0].rack.clear();
    game_state.players[0].rack.extend(&req.rack);

    let vocab_view = movegen::Vocab::bare(&kwg.kwg);
    let board_snapshot =
        &movegen::BoardSnapshot::new(&kibitzer.board_tiles, &game_config, &vocab_view, &klv.klv);

    let answer = ScoredPlaysJson {
        plays: &req.plays,
        scoring: std::cell::RefCell::new(PlayScoring {
            ps: &mut room.ps,
            board_snapshot,
            game_state,
            words: &mut room.words,
            word_ends: &mut room.word_ends,
        }),
    };
    Ok(try_json_kept(&game_config, &answer)?.ok_or(OUT_OF_MEMORY)?)
}

// what scoring a play reads, and the invalid words it finds, kept by the room
// as one list of tiles and where each word ends
struct PlayScoring<'a, 'b> {
    ps: &'a mut play_scorer::PlayScorer,
    board_snapshot: &'a movegen::BoardSnapshot<'b, kwg::Node24, kwg::Node24>,
    game_state: &'a game_state::GameState,
    words: &'a mut Vec<u8>,
    word_ends: &'a mut Vec<usize>,
}

// a scored play as ScoredPlay writes it, its words and play read where they
// are held
#[derive(serde::Serialize)]
#[serde(tag = "result")]
enum ScoredPlayRef<'a> {
    #[serde(rename = "error")]
    Error { error: String },
    #[serde(rename = "scored")]
    Scored {
        canonical: bool,
        valid: bool,
        invalid_words: WordsJson<'a>,
        #[serde(flatten)]
        json_play_with_equity: kibitzer::JsonPlayRefWithEquity<'a>,
    },
}

// words held as one list of tiles and each word's end, written as a list of
// lists
struct WordsJson<'a> {
    words: &'a [u8],
    ends: &'a [usize],
}

impl serde::Serialize for WordsJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let starts = std::iter::once(0).chain(self.ends.iter().copied());
        serializer.collect_seq(
            starts
                .zip(self.ends)
                .map(|(from, &to)| &self.words[from..to]),
        )
    }
}

// a request's plays, each scored as it is written, so that no list of results
// is made
struct ScoredPlaysJson<'a, 'b> {
    plays: &'a [kibitzer::JsonPlay],
    scoring: std::cell::RefCell<PlayScoring<'a, 'b>>,
}

impl serde::Serialize for ScoredPlaysJson<'_, '_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.plays.len()))?;
        let mut scoring = self.scoring.borrow_mut();
        let PlayScoring {
            ps,
            board_snapshot,
            game_state,
            words,
            word_ends,
        } = &mut *scoring;
        for json_play in self.plays {
            let adjusted = decode_json_play(json_play).and_then(|play| {
                ps.validate_play(board_snapshot, game_state, &play)
                    .map(|adjusted| (play, adjusted))
                    .map_err(|err| err.to_string())
            });
            let (play, adjusted_play) = match adjusted {
                Err(err) => {
                    seq.serialize_element(&ScoredPlayRef::Error { error: err })?;
                    continue;
                }
                Ok(plays) => plays,
            };
            let is_canonical = adjusted_play.is_none();
            let mut canonical_play = adjusted_play.unwrap_or(play);
            let recounted_score = ps.compute_score(board_snapshot, &canonical_play);
            if let movegen::Play::Place { ref mut score, .. } = canonical_play {
                *score = equity::Equity::new(recounted_score);
            }
            let recounted_equity = ps
                .compute_equity(
                    board_snapshot,
                    game_state,
                    &canonical_play,
                    move_filter::LEAVE_SCALE_DENOM,
                    recounted_score,
                )
                .map_err(serde::ser::Error::custom)?;
            words.clear();
            word_ends.clear();
            ps.find_invalid_words(board_snapshot, &canonical_play, |word| {
                words.extend_from_slice(word);
                word_ends.push(words.len());
            });
            seq.serialize_element(&ScoredPlayRef::Scored {
                canonical: is_canonical,
                valid: word_ends.is_empty(),
                invalid_words: WordsJson {
                    words,
                    ends: word_ends,
                },
                json_play_with_equity: kibitzer::JsonPlayRefWithEquity {
                    equity: recounted_equity as f64 / equity::SCALE as f64,
                    play: (&canonical_play).into(),
                },
            })?;
        }
        seq.end()
    }
}

// an analyzer's calls: the letters that fit every empty square beside a tile,
// and sims a caller steps, stops, resumes, and changes between calls. Requests
// and answers are JSON strings, as analyze's are, and every failure is an
// error the call throws, none a trap; each call is a thin export over a part
// that returns its own errors.

// the tables a request names, as the caches hold them
struct Tables {
    kwg: std::sync::Arc<CachedKwg>,
    klv: std::sync::Arc<CachedKlv>,
    game_config: std::sync::Arc<CachedRules>,
}

// each checked against the rules: a word graph or leave table with tiles the
// rules lack is refused
fn tables(lexicon: &str, leave: &str, rules: &str) -> Result<Tables, String> {
    let kwg =
        (CACHED_KWG.read().map_err(err_to_str)?.get(lexicon).cloned()).ok_or("missing kwg")?;
    let klv = (CACHED_KLV.read().map_err(err_to_str)?.get(leave).cloned()).ok_or("missing klv")?;
    let game_config = (CACHED_GAME_CONFIG
        .read()
        .map_err(err_to_str)?
        .get(rules)
        .cloned())
    .ok_or("missing game_config")?;
    let alphabet_len = game_config.alphabet().len();
    if !kwg.fits_alphabet(alphabet_len) {
        return Err(format!(
            "lexicon: has tiles the {rules} rules do not have",
            rules = error::Quoted(&rules)
        ));
    }
    if !klv.fits_alphabet(alphabet_len) {
        return Err(format!(
            "leave: has tiles the {rules} rules do not have",
            rules = error::Quoted(&rules)
        ));
    }
    Ok(Tables {
        kwg,
        klv,
        game_config,
    })
}

// draw_value_prepare: the position before a draw (the board, the leave the
// drawer kept, and the tiles the draw came from: the bag, the true one where
// both racks are known) under the lexicon, the leave table, and the rules
#[derive(serde::Deserialize)]
struct DrawValuePrepareRequest {
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    leave: String,
    rules: String,
    kept: Vec<u8>,
    unseen: Vec<u8>,
}

// draw_value_of: the tiles drawn
#[derive(serde::Deserialize)]
struct DrawValueOfRequest {
    drawn: Vec<u8>,
}

// draw_value_prepare's answer: the mean and the standard deviation of the
// value over every draw, and their ways as draws
#[derive(serde::Serialize)]
struct DrawValuePrepared {
    mean: f64,
    sd: f64,
    draws: DrawsCount,
}

// draw_value_of's answer: wolges's simmer::DrawValue, its deviation as sd and
// its ways as draws
#[derive(serde::Serialize)]
struct DrawValueAnswer {
    value: f64,
    vs_average: f64,
    below: f64,
    equal: f64,
    mean: f64,
    sd: f64,
    draws: DrawsCount,
}

// a count of ways: exact, a JSON integer, where it fits 128 bits; past that, a
// JSON float (null past a float's range)
#[derive(serde::Serialize)]
#[serde(untagged)]
enum DrawsCount {
    Exact(u128),
    Float(f64),
}

impl From<simmer::Ways> for DrawsCount {
    fn from(ways: simmer::Ways) -> Self {
        match ways {
            simmer::Ways::Exact(ways) => Self::Exact(ways),
            ways => Self::Float(ways.count()),
        }
    }
}

// the draws draw_value_prepare valued, kept for draw_value_of until the next
// prepare (one prepared board an instance), the rack each rack generated is
// written in, and its count of the racks; buffers kept, only grown
static DRAW_VALUE_ROOM: std::sync::Mutex<(simmer::DrawValueRoom, Vec<u8>, Vec<usize>)> =
    std::sync::Mutex::new((simmer::DrawValueRoom::empty(), Vec::new(), Vec::new()));

// every draw unseen allows to kept, each rack (kept and a draw) valued by the
// equity of its best play on the board, in points, kept for draw_value_of
#[wasm_bindgen]
pub fn draw_value_prepare(req_str: String) -> Result<String, JsValue> {
    Ok(do_draw_value_prepare(&req_str)?)
}

fn do_draw_value_prepare(req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<DrawValuePrepareRequest>(req_str).map_err(err_to_str)?;
    let Tables {
        kwg,
        klv,
        game_config,
    } = tables(&req.lexicon, &req.leave, &req.rules)?;
    // the board read alone: kept and unseen are taken as given
    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &[], &req.board_tiles)
        .map_err(wolges_err)?;
    let len = usize::from(game_config.alphabet().len());
    let kept = tally_of(len, "kept", &req.kept)?;
    let unseen = tally_of(len, "unseen", &req.unseen)?;
    let (kept, unseen) = (&kept[..len], &unseen[..len]);
    let vocab = movegen::Vocab::bare(&kwg.kwg);
    let board_snapshot =
        &movegen::BoardSnapshot::new(&kibitzer.board_tiles, &game_config, &vocab, &klv.klv);
    let mut move_generator = game_config.lend()?;
    // each rack generated while the draws are few, else the census sheet in
    // the inference tables of these rules and this leave table, kept for the
    // next call as infer keeps them (rules no sheet is made for generate each
    // rack)
    let mut room = DRAW_VALUE_ROOM.lock().map_err(err_to_str)?;
    let (value_room, rack, ways) = &mut *room;
    let k = infer::draw_size(&game_config, kept, unseen).map_err(wolges_err)?;
    let generate = (game_config.supports(game_config::Op::Inference).is_err())
        || infer::draw_value_generates(&vocab, &kibitzer.board_tiles, (unseen, k), ways);
    if generate {
        infer::draw_value_generated(
            (value_room, rack),
            &mut move_generator,
            board_snapshot,
            (kept, unseen),
        )
    } else {
        let mut cached = CACHED_INFER.lock().map_err(err_to_str)?;
        let tables = held_infer_tables(&mut cached, (&req.rules, &req.leave), &game_config, &klv)?;
        infer::draw_value_best(
            tables,
            value_room,
            &mut move_generator,
            board_snapshot,
            (kept, unseen),
        )
    }
    .map_err(wolges_err)?;
    let (mean, sd, ways) = value_room.prepared().ok_or("no draws prepared")?;
    serde_json::to_string(&DrawValuePrepared {
        mean,
        sd,
        draws: ways.into(),
    })
    .map_err(err_to_str)
}

// a draw's value as draw_value_prepare valued it, and where it stands among
// every draw: read from what was prepared, no move generated
#[wasm_bindgen]
pub fn draw_value_of(req_str: String) -> Result<String, JsValue> {
    Ok(do_draw_value_of(&req_str)?)
}

fn do_draw_value_of(req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<DrawValueOfRequest>(req_str).map_err(err_to_str)?;
    let room = DRAW_VALUE_ROOM.lock().map_err(err_to_str)?;
    let value_room = &room.0;
    if value_room.prepared().is_none() {
        return Err("nothing prepared: call draw_value_prepare first".into());
    }
    let len = value_room.letters();
    let drawn = tally_of(len, "drawn", &req.drawn)?;
    let value = value_room.of(&drawn[..len]).map_err(wolges_err)?;
    serde_json::to_string(&DrawValueAnswer {
        value: value.value,
        vs_average: value.vs_average,
        below: value.below,
        equal: value.equal,
        mean: value.mean,
        sd: value.deviation,
        draws: value.ways.into(),
    })
    .map_err(err_to_str)
}

// a tally a tile of len letters, what naming the tiles' field: the file
// formats number at most 64 tiles
fn tally_of(len: usize, what: &str, tiles: &[u8]) -> Result<[u8; 64], String> {
    let mut tally = [0u8; 64];
    for &tile in tiles {
        match tally[..len.min(64)].get_mut(usize::from(tile)) {
            Some(count) if *count < u8::MAX => *count += 1,
            _ => return Err(format!("{what}: {tile} is no tile of the rules")),
        }
    }
    Ok(tally)
}

// hooks: a board, as analyze's, with its lexicon and rules
#[derive(serde::Deserialize)]
struct HooksRequest {
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    rules: String,
}

// an empty square: the letters that make the across run of tiles through it a
// word, and those that make the down run one; null where no tile is beside it
// that way, so no word is made that way
#[derive(serde::Serialize)]
struct HookSquare {
    row: i8,
    col: i8,
    across: Option<Vec<u8>>,
    down: Option<Vec<u8>>,
}

// every empty square with a tile beside it, row by row
#[derive(serde::Serialize)]
struct HooksAnswer {
    squares: Vec<HookSquare>,
}

#[wasm_bindgen]
pub fn hooks(req_str: String) -> Result<String, JsValue> {
    Ok(do_hooks(&req_str)?)
}

fn do_hooks(req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<HooksRequest>(req_str).map_err(err_to_str)?;
    let kwg = (CACHED_KWG
        .read()
        .map_err(err_to_str)?
        .get(&req.lexicon)
        .cloned())
    .ok_or("missing kwg")?;
    let game_config = (CACHED_GAME_CONFIG
        .read()
        .map_err(err_to_str)?
        .get(&req.rules)
        .cloned())
    .ok_or("missing game_config")?;
    if !kwg.fits_alphabet(game_config.alphabet().len()) {
        return Err(format!(
            "lexicon: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }
    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &[], &req.board_tiles)
        .map_err(wolges_err)?;
    let dim = game_config.board_layout().dim();
    // the cross sets wolges's move generator reads: for each square, the
    // letters that make the run of tiles down through it a word and those that
    // make the run across one, each 0 when no tile is beside it that way
    let mut hooks = vec![(0u64, 0u64); kibitzer.board_tiles.len()];
    game_config.lend()?.gen_hooks(
        &movegen::BoardSnapshot::new(
            &kibitzer.board_tiles,
            &game_config,
            &movegen::Vocab::bare(&kwg.kwg),
            &game_config.no_leaves,
        ),
        |idx, down, across| hooks[idx] = (down, across),
    );
    let alphabet_len = game_config.alphabet().len();
    let letters = |bits: u64| {
        (bits != 0).then(|| {
            (1..alphabet_len)
                .filter(|&tile| bits >> tile & 1 != 0)
                .collect::<Vec<_>>()
        })
    };
    let mut squares = Vec::new();
    for r in 0..dim.rows {
        for c in 0..dim.cols {
            let idx = r as usize * dim.cols as usize + c as usize;
            let (down, across) = hooks[idx];
            if kibitzer.board_tiles[idx] != 0 || down | across == 0 {
                continue;
            }
            squares.push(HookSquare {
                row: r,
                col: c,
                across: letters(across),
                down: letters(down),
            });
        }
    }
    serde_json::to_string(&HooksAnswer { squares }).map_err(err_to_str)
}

// infer: the leaves the player who just moved may have kept, from that move,
// as wolges's sims infer them: the board before it, the rack of the one who
// watches (empty for one who sees none), the move as a sim takes one (an
// exchange's tiles read only for how many), how far it may fall short of a
// rack's best (fuzz, in points), and how many of the likeliest leaves to list.
// The leaves, weighted to sum to 1 and millions of them at times, stay here
// under a handle sim_new and sim_set take; none when nothing is inferred, as
// when the bag is empty or the move's draw empties it
#[derive(serde::Deserialize)]
struct InferRequest {
    rack: Vec<u8>,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    leave: String,
    rules: String,
    play: SimPlay,
    fuzz: f64,
    list: usize,
    weigh_passes: bool,
}

// a leave a player may have kept, and its weight
#[derive(Clone, serde::Deserialize, serde::Serialize)]
struct WeightedLeave {
    tiles: Vec<u8>,
    weight: f64,
}

// an inference: its handle, how many leaves it holds, and as many of the
// likeliest as were asked, the likeliest first, those alike in their tiles'
// order
#[derive(serde::Serialize)]
struct InferAnswer {
    handle: u32,
    count: usize,
    leaves: Vec<WeightedLeave>,
    tiles: Vec<InferTile>, // one a tile, in tile order (0 the blank)
}

// a tile (its place in the list), what the inference says of it: the chance
// the opponent's rack holds one or more, the rack its kept leave by the
// inference's weights and the rest dealt from the tiles unseen less that leave
// (held), or dealt from the tiles unseen alone (prior)
#[derive(serde::Serialize)]
struct InferTile {
    held: f64,
    prior: f64,
}

// each tile's InferTile: unseen, the tiles unseen after the play (a count each
// tile); rack, the tiles the opponent's rack holds; leaves, the inference's
// leaves, their weights summing to 1 (none: held is prior)
fn infer_tiles<'a>(
    unseen: &[u8],
    rack: usize,
    leaves: impl Iterator<Item = (&'a [u8], f64)>,
) -> Vec<InferTile> {
    let total = unseen.iter().map(|&count| count as usize).sum::<usize>();
    // the chance a rack of more tiles dealt from left (n tiles) holds tile
    let dealt = |left: &[u8], n: usize, more: usize, tile: usize| {
        let others = n - left[tile] as usize;
        1.0 - choose(others, more) / choose(n, more)
    };
    let prior = (0..unseen.len())
        .map(|tile| dealt(unseen, total, rack.min(total), tile))
        .collect::<Vec<_>>();
    let mut held = vec![0.0; unseen.len()];
    let mut left = vec![0u8; unseen.len()];
    let mut any = false;
    for (leave, weight) in leaves {
        any = true;
        left.copy_from_slice(unseen);
        for &tile in leave {
            left[tile as usize] = left[tile as usize].saturating_sub(1);
        }
        let n = total - leave.len().min(total);
        let more = rack.saturating_sub(leave.len()).min(n);
        for (tile, held) in held.iter_mut().enumerate() {
            *held += weight
                * if leave.contains(&(tile as u8)) {
                    1.0
                } else {
                    dealt(&left, n, more, tile)
                };
        }
    }
    let held = if any { held } else { prior.clone() };
    (held.into_iter().zip(prior))
        .map(|(held, prior)| InferTile { held, prior })
        .collect()
}

// an inference's leaves and, after an exchange, the racks its mover may hold
// now (the draw came before the tiles thrown back went in), each shared with
// the sims given them
#[derive(Clone)]
struct Inferred {
    leaves: std::sync::Arc<infer::PackedLeaves>,
    racks: Option<std::sync::Arc<infer::ExchangeRacks>>,
    // the tiles unseen after the move (a count each tile) and the tiles the
    // opponent's rack holds, as infer read them; none for an inference
    // imported without racks
    read_for: Option<(Vec<u8>, usize)>,
}

// infer_tiles after an exchange: held, the chance the racks its mover may hold
// now (each whole, nothing dealt from the tiles unseen) hold one or more;
// prior as infer_tiles's
fn exchange_tiles(unseen: &[u8], rack: usize, racks: &infer::ExchangeRacks) -> Vec<InferTile> {
    let mut tiles = infer_tiles(unseen, rack, std::iter::empty());
    let mut held = vec![0.0; unseen.len()];
    let mut total = 0.0;
    racks.each_rack(|_, counts, weight| {
        total += weight;
        for (held, &count) in held.iter_mut().zip(counts) {
            if count > 0 {
                *held += weight;
            }
        }
    });
    if total > 0.0 {
        for (tile, held) in tiles.iter_mut().zip(held) {
            tile.held = held / total;
        }
    }
    tiles
}

// the inferences made, by handle; a handle is never used twice
#[derive(Default)]
struct Inferences {
    made: u32,
    live: fash::MyHashMap<u32, Inferred>,
}

static INFERENCES: std::sync::LazyLock<std::sync::Mutex<Inferences>> =
    std::sync::LazyLock::new(Default::default);

fn no_inference(handle: u32) -> String {
    format!("inference {handle}: none such, or freed")
}

// the n likeliest of these leaves (every one, if no more), as InferAnswer
// lists them: found by a selection, so that a few of millions are not a whole
// sort
fn likeliest(leaves: &infer::PackedLeaves, n: usize) -> Vec<WeightedLeave> {
    let n = n.min(leaves.len());
    if n == 0 {
        return Vec::new();
    }
    let order = |a: &u32, b: &u32| {
        let (a, b) = (*a as usize, *b as usize);
        (leaves.weight(b).total_cmp(&leaves.weight(a)))
            .then_with(|| leaves.leave(a).cmp(leaves.leave(b)))
    };
    let mut at = (0..leaves.len() as u32).collect::<Vec<_>>();
    if n < at.len() {
        at.select_nth_unstable_by(n - 1, order);
        at.truncate(n);
    }
    at.sort_unstable_by(order);
    (at.into_iter())
        .map(|i| WeightedLeave {
            tiles: leaves.leave(i as usize).to_vec(),
            weight: leaves.weight(i as usize),
        })
        .collect()
}

// the inference tables made for a rules and a leave table (the multiset
// lattice with the table's values on it, and an inference's scratch)
struct HeldInfer {
    rules: String,
    leave: String,
    tables: infer::InferTables,
}

// the inference tables of the rules and the leave table infer was last asked
// about, made by the first infer to need them. One set at a time, as a set
// holds two numbers for each multiset of up to a rack's tiles: infer asked
// about other rules or another table makes its own in their place, and the
// table loaded again or evicted takes them along
static CACHED_INFER: std::sync::Mutex<Option<HeldInfer>> = std::sync::Mutex::new(None);

// the inference tables of these rules and this leave table: the set held if it
// is theirs, else made in its place
fn held_infer_tables<'a>(
    cached: &'a mut Option<HeldInfer>,
    (rules, leave): (&str, &str),
    game_config: &game_config::GameConfig,
    klv: &CachedKlv,
) -> Result<&'a mut infer::InferTables, String> {
    if !(cached.as_ref()).is_some_and(|held| held.rules == rules && held.leave == leave) {
        // the set held goes before the next is made, never two at once
        *cached = None;
        let tables = infer::InferTables::new(game_config, &klv.klv).map_err(wolges_err)?;
        *cached = Some(HeldInfer {
            rules: rules.to_owned(),
            leave: leave.to_owned(),
            tables,
        });
    }
    Ok(&mut cached.as_mut().ok_or("no inference tables")?.tables)
}

fn forget_infer_tables(leave: &str) -> Result<(), String> {
    let mut cached = CACHED_INFER.lock().map_err(err_to_str)?;
    if cached.as_ref().is_some_and(|held| held.leave == leave) {
        *cached = None;
    }
    Ok(())
}

// the leaves inferred, as InferAnswer
#[wasm_bindgen]
pub fn infer(req_str: String) -> Result<String, JsValue> {
    Ok(do_infer(&req_str)?)
}

// inference knows the observed play, but not the rack that made it. Check
// coordinates and tile codes before the inference scores and tallies it.
fn check_infer_play(rules: &CachedRules, play: &movegen::Play) -> Result<(), String> {
    match play {
        movegen::Play::Exchange { tiles } => {
            let rack_size = rules.rack_size() as usize;
            if tiles.len() > rack_size {
                return Err(format!("play: at most {rack_size} tiles can be exchanged"));
            }
        }
        movegen::Play::Place {
            down,
            lane,
            idx,
            word,
            ..
        } => {
            let dim = rules.board_layout().dim();
            let (lanes, width) = if *down {
                (dim.cols, dim.rows)
            } else {
                (dim.rows, dim.cols)
            };
            if !(0..lanes).contains(lane)
                || !(0..width).contains(idx)
                || word.is_empty()
                || word.len() > (width - *idx) as usize
            {
                return Err("play: word is outside the board".into());
            }
            if word
                .iter()
                .any(|&tile| (tile & 0x7f) >= rules.alphabet().len())
            {
                return Err("play: tile is outside the alphabet".into());
            }
        }
    }
    Ok(())
}

fn do_infer(req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<InferRequest>(req_str).map_err(err_to_str)?;
    let challenged_off = matches!(
        req.play,
        SimPlay::Play {
            challenged_off: true,
            ..
        }
    );
    let Tables {
        kwg,
        klv,
        game_config,
    } = tables(&req.lexicon, &req.leave, &req.rules)?;
    let play = req.play.to_play().map_err(|err| format!("play: {err}"))?;
    check_infer_play(&game_config, &play)?;
    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &req.rack, &req.board_tiles)
        .map_err(wolges_err)?;
    let mut move_generator = game_config.lend()?;
    let mut cached = CACHED_INFER.lock().map_err(err_to_str)?;
    let tables = held_infer_tables(&mut cached, (&req.rules, &req.leave), &game_config, &klv)?;
    // after an exchange, what it carries too: the racks its mover may hold now
    let exchange = matches!(play, movegen::Play::Exchange { .. });
    let mut leaves = infer::PackedLeaves::new();
    let mut carried = infer::Carried::default();
    infer::kept_leaves_carried_into_lean(
        tables,
        &mut move_generator,
        &movegen::BoardSnapshot::new(
            &kibitzer.board_tiles,
            &game_config,
            &movegen::Vocab::bare(&kwg.kwg),
            &klv.klv,
        ),
        &req.rack,
        (&play, infer::Held::Any),
        infer::InferOptions {
            fuzz: req.fuzz,
            threads: 1,
            weigh_passes: req.weigh_passes,
        },
        (&mut leaves, exchange.then_some(&mut carried)),
    )
    .map_err(wolges_err)?;
    let racks = infer::ExchangeRacks::of(tables, &carried).map(std::sync::Arc::new);
    drop(carried);
    drop(cached);
    let placed = match &play {
        movegen::Play::Place { word, .. } if challenged_off => (word.iter())
            .filter(|&&tile| tile != 0)
            .map(|&tile| if tile & 0x80 != 0 { 0 } else { tile })
            .collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    if !placed.is_empty() {
        let mut held = infer::PackedLeaves::new();
        let mut tiles = Vec::new();
        for i in 0..leaves.len() {
            tiles.clear();
            tiles.extend_from_slice(leaves.leave(i));
            tiles.extend_from_slice(&placed);
            tiles.sort_unstable();
            held.push(&tiles, leaves.weight(i)).map_err(wolges_err)?;
        }
        leaves = held;
    }
    leaves.normalize();
    let listed = likeliest(&leaves, req.list);
    let count = leaves.len();
    // the tiles unseen after the play: those it placed are on the board, but
    // for a play challenged off
    let mut unseen = kibitzer.available_tally.clone();
    if let movegen::Play::Place { word, .. } = play
        && !challenged_off
    {
        for &tile in word.iter().filter(|&&tile| tile != 0) {
            let tile = if tile & 0x80 != 0 { 0 } else { tile as usize };
            unseen[tile] = unseen[tile].saturating_sub(1);
        }
    }
    let num_unseen = unseen.iter().map(|&count| count as usize).sum::<usize>();
    let rack = (game_config.rack_size() as usize).min(num_unseen);
    let tiles = match &racks {
        Some(racks) => exchange_tiles(&unseen, rack, racks),
        None => infer_tiles(
            &unseen,
            rack,
            (0..count).map(|i| (leaves.leave(i), leaves.weight(i))),
        ),
    };
    let mut inferences = INFERENCES.lock().map_err(err_to_str)?;
    let handle = (inferences.made.checked_add(1)).ok_or("too many inferences made")?;
    inferences.made = handle;
    inferences.live.insert(
        handle,
        Inferred {
            leaves: std::sync::Arc::new(leaves),
            racks,
            read_for: Some((unseen, rack)),
        },
    );
    drop(inferences);
    serde_json::to_string(&InferAnswer {
        handle,
        count,
        leaves: listed,
        tiles,
    })
    .map_err(err_to_str)
}

// an inference let go; a sim given it keeps its leaves
#[wasm_bindgen]
pub fn infer_free(handle: u32) -> Result<(), JsValue> {
    Ok(do_infer_free(handle)?)
}

fn do_infer_free(handle: u32) -> Result<(), String> {
    let mut inferences = INFERENCES.lock().map_err(err_to_str)?;
    (inferences.live.remove(&handle))
        .map(|_| ())
        .ok_or_else(|| no_inference(handle))
}

// an inference as bytes, for infer_import in another instance: the count of
// leaves and of their tiles in all (each a u32, little-endian), each leave's
// length (a byte each), every leave's tiles one after another, and each
// leave's weight (an f64 each, little-endian), all in the order held; then,
// after an exchange, the racks its mover may hold now: the byte 1, the rack's
// size and the count of letters (a byte each), each letter's count unseen (a
// byte each), the count of racks (a u32, little-endian), and each rack's
// weight (an f64 each, little-endian), every rack of the rack's size in rank
// order
#[wasm_bindgen]
pub fn infer_export(handle: u32) -> Result<Vec<u8>, JsValue> {
    Ok(do_infer_export(handle)?)
}

fn do_infer_export(handle: u32) -> Result<Vec<u8>, String> {
    let Inferred { leaves, racks, .. } = (INFERENCES.lock().map_err(err_to_str)?.live.get(&handle))
        .cloned()
        .ok_or_else(|| no_inference(handle))?;
    let count = leaves.len();
    let tiles = (0..count).map(|i| leaves.leave(i).len()).sum::<usize>();
    let too_many = || "inference: too many leaves to export".to_string();
    let header = [
        u32::try_from(count).map_err(|_| too_many())?,
        u32::try_from(tiles).map_err(|_| too_many())?,
    ];
    let racks_len = match &racks {
        Some(racks) => (racks.weights().len().checked_mul(8))
            .and_then(|len| len.checked_add(7 + racks.pool().len()))
            .ok_or_else(too_many)?,
        None => 0,
    };
    let len = (count.checked_mul(9))
        .and_then(|len| {
            len.checked_add(tiles)?
                .checked_add(8)?
                .checked_add(racks_len)
        })
        .ok_or_else(too_many)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).map_err(|_| OUT_OF_MEMORY)?;
    for n in header {
        bytes.extend_from_slice(&n.to_le_bytes());
    }
    for i in 0..count {
        let leave = leaves.leave(i);
        bytes.push(u8::try_from(leave.len()).map_err(|_| too_many())?);
    }
    for i in 0..count {
        bytes.extend_from_slice(leaves.leave(i));
    }
    for i in 0..count {
        bytes.extend_from_slice(&leaves.weight(i).to_le_bytes());
    }
    if let Some(racks) = racks {
        let small = |n: usize| u8::try_from(n).map_err(|_| too_many());
        bytes.extend_from_slice(&[1, small(racks.rack_size())?, small(racks.pool().len())?]);
        bytes.extend_from_slice(racks.pool());
        let n = u32::try_from(racks.weights().len()).map_err(|_| too_many())?;
        bytes.extend_from_slice(&n.to_le_bytes());
        for &weight in racks.weights() {
            bytes.extend_from_slice(&weight.to_le_bytes());
        }
    }
    Ok(bytes)
}

// infer_export's bytes as a new inference here, its handle as infer's, freed
// by infer_free, an exchange's racks with it where the bytes hold them; bytes
// that do not add up are refused
#[wasm_bindgen]
pub fn infer_import(bytes: &[u8]) -> Result<u32, JsValue> {
    Ok(do_infer_import(bytes)?)
}

fn do_infer_import(bytes: &[u8]) -> Result<u32, String> {
    let wrong = || "infer_import: the bytes do not add up".to_string();
    let (head, rest) = bytes.split_at_checked(8).ok_or_else(wrong)?;
    let (count, tiles) = head.split_at(4);
    let count = u32::from_le_bytes(count.try_into().map_err(|_| wrong())?) as usize;
    let tiles = u32::from_le_bytes(tiles.try_into().map_err(|_| wrong())?) as usize;
    let (lens, rest) = rest.split_at_checked(count).ok_or_else(wrong)?;
    let (all, rest) = rest.split_at_checked(tiles).ok_or_else(wrong)?;
    let (weights, more) = rest
        .split_at_checked(count.checked_mul(8).ok_or_else(wrong)?)
        .ok_or_else(wrong)?;
    if lens.iter().map(|&len| len as usize).sum::<usize>() != tiles {
        return Err(wrong());
    }
    // after the leaves, an exchange's racks, where the bytes go on
    let racks = match more {
        [] => None,
        [1, rack_size, num_letters, more @ ..] => {
            let (pool, more) = more
                .split_at_checked(*num_letters as usize)
                .ok_or_else(wrong)?;
            let (n, more) = more.split_at_checked(4).ok_or_else(wrong)?;
            let n = u32::from_le_bytes(n.try_into().map_err(|_| wrong())?) as usize;
            if Some(more.len()) != n.checked_mul(8) {
                return Err(wrong());
            }
            let mut weights = Vec::new();
            weights.try_reserve_exact(n).map_err(|_| OUT_OF_MEMORY)?;
            weights.extend(
                more.as_chunks::<8>()
                    .0
                    .iter()
                    .map(|w| f64::from_le_bytes(*w)),
            );
            Some(std::sync::Arc::new(
                infer::ExchangeRacks::from_weights(pool, *rack_size as usize, weights)
                    .map_err(|e| format!("infer_import: {e}"))?,
            ))
        }
        _ => return Err(wrong()),
    };
    let mut leaves = infer::PackedLeaves::new();
    leaves
        .try_reserve(count, tiles)
        .map_err(|_| OUT_OF_MEMORY)?;
    let mut start = 0;
    for (&len, weight) in lens.iter().zip(weights.as_chunks::<8>().0) {
        let end = start + len as usize;
        let weight = f64::from_le_bytes(*weight);
        leaves
            .push(&all[start..end], weight)
            .map_err(|e| format!("infer_import: {e}"))?;
        start = end;
    }
    let mut inferences = INFERENCES.lock().map_err(err_to_str)?;
    if inferences.live.try_reserve(1).is_err() {
        return Err(OUT_OF_MEMORY.into());
    }
    let handle = (inferences.made.checked_add(1)).ok_or("too many inferences made")?;
    inferences.made = handle;
    let read_for = (racks.as_ref()).map(|racks| (racks.pool().to_vec(), racks.rack_size()));
    inferences.live.insert(
        handle,
        Inferred {
            leaves: std::sync::Arc::new(leaves),
            racks,
            read_for,
        },
    );
    Ok(handle)
}

// infer_pair: two tiles (the blank is 0, the same tile twice is the chance of
// one or more of it); the tiles unseen after the move (a count each tile) and
// the tiles the opponent's rack holds, each null for what infer read them as
#[derive(serde::Deserialize)]
struct InferPairRequest {
    tiles: [u8; 2],
    #[serde(deserialize_with = "nullable")]
    unseen: Option<Vec<u8>>,
    #[serde(deserialize_with = "nullable")]
    rack: Option<usize>,
}

// what an inference says of two tiles together: the chance the opponent's
// rack holds one or more of each (held), and the chance with the whole rack
// dealt from the tiles unseen (prior), as InferTile says it of one
#[wasm_bindgen]
pub fn infer_pair(handle: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_infer_pair(handle, &req_str)?)
}

// an inference's own, by its handle: what it was made for, and the leaves and
// racks as the wolges inference holds them
fn inference_of(handle: u32) -> Result<Inferred, String> {
    (INFERENCES.lock().map_err(err_to_str)?.live.get(&handle))
        .cloned()
        .ok_or_else(|| no_inference(handle))
}

fn do_infer_pair(handle: u32, req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<InferPairRequest>(req_str).map_err(err_to_str)?;
    let inference = inference_of(handle)?;
    let missing = || "infer_pair: this inference was imported without its tiles unseen";
    let unseen = match req.unseen {
        Some(unseen) => unseen,
        None => (inference.read_for.as_ref().ok_or_else(missing))?.0.clone(),
    };
    let rack = match req.rack {
        Some(rack) => rack,
        None => (inference.read_for.as_ref().ok_or_else(missing))?.1,
    };
    let (a, b) = (req.tiles[0] as usize, req.tiles[1] as usize);
    let (held, prior) = inferred::Inferred {
        leaves: inference.leaves,
        racks: inference.racks,
    }
    .pair_chance(&unseen, rack, (a, b), &mut Vec::new())
    .map_err(wolges_err)?;
    serde_json::to_string(&InferTile { held, prior }).map_err(err_to_str)
}

// infer_leave: the tiles of a leave, in any order; the tiles unseen after the
// move, null for what infer read them as
#[derive(serde::Deserialize)]
struct InferLeaveRequest {
    tiles: Vec<u8>,
    #[serde(deserialize_with = "nullable")]
    unseen: Option<Vec<u8>>,
}

// an inference's weight of a leave: its weight, or null with the reason the
// inference holds none ("cannot be made", "wrong size", or "weight 0")
#[derive(serde::Serialize)]
struct InferLeave {
    weight: Option<f64>,
    reason: Option<&'static str>,
}

#[wasm_bindgen]
pub fn infer_leave(handle: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_infer_leave(handle, &req_str)?)
}

fn do_infer_leave(handle: u32, req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<InferLeaveRequest>(req_str).map_err(err_to_str)?;
    let inference = inference_of(handle)?;
    let unseen = match req.unseen {
        Some(unseen) => unseen,
        None => (inference.read_for.as_ref())
            .ok_or("infer_leave: this inference was imported without its tiles unseen")?
            .0
            .clone(),
    };
    let found = inferred::Inferred {
        leaves: inference.leaves,
        racks: inference.racks,
    }
    .find_leave(&req.tiles, &unseen, (&mut Vec::new(), &mut Vec::new()));
    let (weight, reason) = match found {
        inferred::LeaveFound::Weight(weight) => (Some(weight), None),
        inferred::LeaveFound::CannotBeMade => (None, Some("cannot be made")),
        inferred::LeaveFound::WrongSize => (None, Some("wrong size")),
        inferred::LeaveFound::ZeroWeight => (None, Some("weight 0")),
    };
    serde_json::to_string(&InferLeave { weight, reason }).map_err(err_to_str)
}

// prune_pays: rules, a board as endgame_new takes one, and how many searches
// the page will run on a graph pruned for it (1 or more)
#[derive(serde::Deserialize)]
struct PrunePaysRequest {
    rules: String,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    uses: u64,
}

// whether pruning the lexicon's graph for this board pays, as wolges's sims
// decide it: the bag the tiles off the board leave once every player holds a
// full rack, whether a blank is off the board, and the uses as the decisions
// that share the graph, each of no limit on its iterations as a sim's
#[wasm_bindgen]
pub fn prune_pays(req_str: String) -> Result<bool, JsValue> {
    Ok(do_prune_pays(&req_str)?)
}

fn do_prune_pays(req_str: &str) -> Result<bool, String> {
    let req = serde_json::from_str::<PrunePaysRequest>(req_str).map_err(err_to_str)?;
    let game_config = (CACHED_GAME_CONFIG
        .read()
        .map_err(err_to_str)?
        .get(&req.rules)
        .cloned())
    .ok_or("missing game_config")?;
    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &[], &req.board_tiles)
        .map_err(wolges_err)?;
    let off_board = (kibitzer.available_tally.iter())
        .map(|&count| count as usize)
        .sum::<usize>();
    let racks = game_config.num_players() as usize * game_config.rack_size() as usize;
    let blanks_on_board = (kibitzer.board_tiles.iter())
        .filter(|&&tile| tile & 0x80 != 0)
        .count();
    Ok(move_picker::late_graph_pays(
        off_board.saturating_sub(racks),
        blanks_on_board < game_config.alphabet().freq(0) as usize,
        u64::MAX,
        req.uses as usize,
    ))
}

// sim_new: a position (rack, board, lexicon, leave, rules, each player's score
// in points, the player to move, and the scoreless turns and the passes in a
// row so far; each player's rack size, by default the mover's rack with full
// racks for the others dealt in turn from the tiles unseen while enough are
// left), the tiles known to be on the opponent's rack ([] for none), the plies
// each rollout plays (null for every ply to the game's end; past them, while
// the bag is empty, it plays on to the game's end), the seed its draws come
// from (null for a random one), and, for a sim run in parts, which part of how
// many this is. A new sim holds no candidates.
#[derive(serde::Deserialize)]
struct SimNewRequest {
    #[serde(deserialize_with = "nullable")]
    shortlist: Option<u32>,
    rack: Vec<u8>,
    // the rack is all the mover holds; false, a rack short of a full one is
    // what is known of it while the tiles unseen allow, the rest of it drawn
    // from them on each iteration
    rack_whole: bool,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    leave: String,
    rules: String,
    scores: Vec<i32>,
    turn: u8,
    zero_turns: u16,
    pass_turns: u16,
    known: Vec<u8>,
    #[serde(deserialize_with = "nullable")]
    plies: Option<usize>, // null: every ply to the game's end
    kept: Vec<WeightedLeave>, // the leaves the opponent may hold, as the caller weighs them
    #[serde(deserialize_with = "nullable")]
    inferred: Option<u32>, // an inference's leaves the opponent may hold, by infer's handle
    opponents_pass: bool,     // the mover's opponents pass in a rollout
    #[serde(deserialize_with = "nullable")]
    seed: Option<u64>,
    part: u64,
    parts: u64,
    // the most memory the wasm may hold while the sim runs, in MiB (none: no
    // cap): the late graph is pruned only where it fits, else the sim walks
    // the lexicon's own, and a step stops, out of memory, once no room is left
    #[serde(deserialize_with = "nullable")]
    max_memory_mb: Option<usize>,
    // the lexicon is already this board's prune (build_kbwg's), taken as it
    // is: never pruned again
    pruned: bool,
    #[serde(deserialize_with = "nullable")]
    positional: Option<String>, // PositionalTerm::parse's text
    #[serde(deserialize_with = "nullable")]
    endgame_search: Option<SimEndgameSearch>,
    #[serde(deserialize_with = "nullable")]
    emptying_search: Option<SimEmptyingSearch>,
    exact_emptying: bool,           // emptying plays valued over every deal
    opponent_unknown: Vec<Vec<u8>>, // words it never forms
    compare_random: bool,           // also rolled with a random rack
    stratified: bool,               // blanks dealt by stratum
}

// a rollout's endgame searched once its bag is empty, plies deep (0: none),
// only where the bag at the decision held at most most_in_bag tiles (null:
// wherever it held any), as simmer::EndgameSearch
#[derive(serde::Deserialize)]
struct SimEndgameSearch {
    plies: u8,
    #[serde(deserialize_with = "nullable")]
    most_in_bag: Option<usize>,
}

// a rollout's move while the bag holds a rack's worth or fewer: of the best
// moves by equity, as many as moves, the one worth the most, one emptying the
// bag valued by a search plies deep (either 0: no such search), as
// simmer::EmptyingSearch
#[derive(serde::Deserialize)]
struct SimEmptyingSearch {
    moves: usize,
    plies: u8,
}

// the rollout policy a sim_new request asks for, each part checked
fn rollout_policy(req: &SimNewRequest) -> Result<simmer::RolloutPolicy, String> {
    let positional = match &req.positional {
        Some(text) => {
            Some(move_picker::PositionalTerm::parse(text).map_err(|e| format!("positional: {e}"))?)
        }
        None => None,
    };
    // a search of 0 plies, or of 0 moves, searches none
    let endgame_search = (req.endgame_search.as_ref()).and_then(|search| {
        Some(simmer::EndgameSearch {
            plies: std::num::NonZeroU8::new(search.plies)?,
            most_in_bag: search.most_in_bag,
        })
    });
    let emptying_search = (req.emptying_search.as_ref()).and_then(|search| {
        Some(simmer::EmptyingSearch {
            moves: std::num::NonZeroUsize::new(search.moves)?,
            plies: std::num::NonZeroU8::new(search.plies)?,
        })
    });
    Ok(simmer::RolloutPolicy {
        positional,
        endgame_search,
        emptying_search,
        exact_emptying: req.exact_emptying,
    })
}

// a field the request must give, null among the values it may take
fn nullable<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    <Option<T> as serde::Deserialize>::deserialize(deserializer)
}

// a play as a caller names one to a sim: as play_score takes one, but its
// score may be left out, since the sim counts it again. Other fields are not
// read. A placement gives "bonus" points added to its score (a challenge's, as
// "[and +5]"; 0 for none), and whether it was "challenged_off" the board: then
// it scores nothing, the tiles go back on the rack, and its turn counts as a
// scoreless one.
#[derive(serde::Deserialize)]
#[serde(tag = "action")]
enum SimPlay {
    #[serde(rename = "exchange")]
    Exchange { tiles: Box<[u8]> },
    #[serde(rename = "play")]
    Play {
        down: bool,
        lane: i8,
        idx: i8,
        word: Box<[i8]>,
        bonus: i32,
        challenged_off: bool,
    },
}

impl SimPlay {
    fn to_play(&self) -> Result<movegen::Play, String> {
        decode_json_play(&match self {
            Self::Exchange { tiles } => kibitzer::JsonPlay::Exchange {
                tiles: tiles.clone(),
            },
            Self::Play {
                down,
                lane,
                idx,
                word,
                ..
            } => kibitzer::JsonPlay::Play {
                down: *down,
                lane: *lane,
                idx: *idx,
                word: word.clone(),
                score: 0,
            },
        })
    }
}

// sim_step: at most this many iterations, at most for this many milliseconds,
// or both, whichever ends first; iterations 0 reads the sim without stepping
// it. Whether to prune, said on every step; to prune, every prune_every
// iterations each running candidate behind the leader by prune_z standard
// errors split over the candidates still running, on the iterations both ran,
// is pruned, a chance to win within prune_decided (0 to 1) of 0 or 1 having
// its game decided. And a play each candidate is compared with, on the
// iterations both ran.
#[derive(serde::Deserialize)]
struct SimStepRequest {
    #[serde(deserialize_with = "nullable")]
    iterations: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    ms: Option<f64>,
    prune: bool,
    #[serde(deserialize_with = "nullable")]
    prune_every: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    prune_z: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    prune_decided: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    against: Option<SimPlay>,
    #[serde(deserialize_with = "nullable")]
    against_id: Option<u32>,
    compact: bool,
    // the sim's cap from this step on, in MiB, as sim_new's max_memory_mb
    #[serde(deserialize_with = "nullable")]
    max_memory_mb: Option<usize>,
}

// how a step prunes: every so many of the sim's iterations, behind by so many
// standard errors, decided within so much of 0 or 1
#[derive(Debug)]
struct Pruning {
    every: u64,
    z: f64,
    decided: f64,
}

// the pruning a step asks for, each of its settings given and checked; none
// when it asks for none
fn pruning_of(req: &SimStepRequest) -> Result<Option<Pruning>, String> {
    if !req.prune {
        return Ok(None);
    }
    let every = req.prune_every.ok_or("prune_every: required to prune")?;
    if every == 0 {
        return Err("prune_every: must be 1 or more".into());
    }
    let z = req.prune_z.ok_or("prune_z: required to prune")?;
    let decided = req
        .prune_decided
        .ok_or("prune_decided: required to prune")?;
    if !(0.0..=1.0).contains(&decided) {
        return Err("prune_decided: must be from 0 to 1".into());
    }
    Ok(Some(Pruning { every, z, decided }))
}

// where a sim's candidate stands: rolled out every iteration, held out by the
// caller, or held out by the sim as behind the leader
#[derive(PartialEq)]
enum SimState {
    Running,
    Paused,
    Pruned,
}

impl SimState {
    fn name(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Pruned => "pruned",
        }
    }
}

// a ply of a candidate's rollouts, over the rollouts that reached it: the
// score made on it, whether that play took a whole rack, and the mover's lead
// from the candidate on, through this ply (the candidate's score and the
// mover's later scores less the other players')
#[derive(Default)]
struct SimPly {
    score: stats::Stats,
    bingo: stats::Stats,
    lead: stats::Stats,
}

// a sim's candidate: its play as the scorer checked it, its score recounted,
// its static equity, where it stands, its rollout's chance to win and equity
// on each of the sim's iterations from the one it joined at (NaN where it sat
// one out), and the statistics of its rollouts: their objective, their change
// in spread with the leaves left counted (the sim's equity, in points) and its
// two parts (the change in spread in points alone, and the leaves left: the
// mover's less the opponent's), the chance to win, and each ply's
struct SimCandidate {
    id: Option<u32>,
    play: movegen::Play,
    challenged_off: bool,
    static_equity: f64,
    state: SimState,
    pinned: bool, // never pruned
    first_iter: u64,
    wins: Vec<f64>,
    equities: Vec<f64>,
    random_wins: Vec<f64>,     // the random arm's chances to win
    random_equities: Vec<f64>, // and its equities
    objective: stats::Stats,
    equity: stats::Stats,
    spread: stats::Stats,
    leaves: stats::Stats,
    win: stats::Stats,
    plies: Vec<SimPly>,
}

impl SimCandidate {
    // a rollout's results taken into the statistics: its objective, equity,
    // points, leaves, and chance to win, and the plies it played (a ply's
    // stats from the first rollout to reach it on)
    fn take_rolled(
        &mut self,
        (rack_size, turn, num_players): (u8, usize, usize),
        (objective, equity, win, points, leaves): (f64, f64, f64, f64, f64),
        played: &[simmer::PlyPlayed],
    ) {
        self.objective.update(objective);
        self.equity.update(equity);
        self.spread.update(points);
        self.leaves.update(leaves);
        self.win.update(win);
        if self.plies.len() < played.len() {
            self.plies.resize_with(played.len(), SimPly::default);
        }
        let mut lead = match &self.play {
            movegen::Play::Place { score, .. } if !self.challenged_off => score.raw() as f64,
            _ => 0.0,
        };
        for (i, (ply, played)) in self.plies.iter_mut().zip(played).enumerate() {
            let score = simmer::spread_points(played.score);
            ply.score.update(score);
            ply.bingo
                .update(if played.tiles == rack_size { 1.0 } else { 0.0 });
            if ply_player(turn, num_players, i) == turn {
                lead += played.score as f64;
            } else {
                lead -= played.score as f64;
            }
            ply.lead.update(lead / equity::SCALE as f64);
        }
    }
}

// a sim a caller steps, stops, resumes, and changes: the position, the tables
// it was made with (held here, so that evicting their names cannot pull them
// away), the simmer prepared on it, the plies a rollout plays (none: every ply
// to the game's end), its seed, which part of how many it is, its iterations
// so far, and its candidates
struct Sim {
    shortlist: Option<shortlist::Shared>,
    game_config: std::sync::Arc<CachedRules>,
    kwg: std::sync::Arc<CachedKwg>,
    klv: std::sync::Arc<CachedKlv>,
    game_state: game_state::GameState,
    simmer: simmer::Simmer<simmer::DefaultRng, u32, false, false, true>,
    pristine: game_state::GameState,
    plies: Option<usize>,
    seed: u64,
    part: u64,
    parts: u64,
    iterations: u64,
    candidates: Vec<SimCandidate>,
    out_of_memory: bool,
    // a step's scratch, kept from step to step: each running candidate's
    // rollout, and the plies the rollouts played
    rows: Vec<(f64, f64, f64, f64, f64, usize)>,
    played: Vec<simmer::PlyPlayed>,
    memory: Option<endgame::MemoryLimit>, // the sim's cap
    theirs: Option<TheirLexicon>,
    random: Option<RandomArm>,
    stratified: bool,
    random_rows: Vec<(f64, f64)>, // the random arm's scratch: win, equity
    midway: Option<SimMidway>,    // an iteration a search stopped
}

// where an iteration a rollout's search stopped (Simmer::search_until) stands,
// each candidate with a row of it rolled out: at the rollouts, or the random
// arm's; one stopped valuing a candidate's every deal is the simmer's to go on
// with (Simmer::value_every_deal)
enum SimMidway {
    Rollouts,
    Random,
}

// the lexicon the opponent knows (sim_new's opponent_unknown), and the move
// generator its moves are found by
struct TheirLexicon {
    kwg: std::sync::Arc<CachedKwg>,
    generator: Movegen,
}

// a sim's arm with the opponent's rack random (sim_new's random_arm): its
// simmer, prepared as the sim's is but for what the opponent holds
struct RandomArm {
    simmer: simmer::Simmer<simmer::DefaultRng, u32, false, false, true>,
    pristine: game_state::GameState,
}

// a sim's cap of max_memory_mb, read as an endgame's is
fn sim_memory(max_memory_mb: Option<usize>) -> Result<Option<endgame::MemoryLimit>, String> {
    Ok(max_memory_mb.map(|mb| endgame::MemoryLimit {
        bytes: cap_bytes(mb.saturating_mul(1 << 20), page_size()),
        held: page_memory,
        reserved: Some(&RESERVED),
    }))
}

// the sims made, by handle; a handle is never used twice
#[derive(Default)]
struct Sims {
    made: u32,
    live: fash::MyHashMap<u32, Sim>,
}

static SIMS: std::sync::LazyLock<std::sync::Mutex<Sims>> =
    std::sync::LazyLock::new(Default::default);

fn no_sim(handle: u32) -> String {
    format!("sim {handle}: none such, or freed")
}

// an iteration's seed from the sim's seed and the iteration's number alone, as
// wolges's move_picker seeds its iterations: a sim's results are the same
// however its steps split it, and sims of other seeds draw apart. A sim run in
// parts numbers its iterations part + 1, part + 1 + parts, and so on, so that
// the parts together run one sim's. The mix is splitmix64's:
// https://prng.di.unimi.it/splitmix64.c
fn iteration_seed(seed: u64, iteration: u64) -> u64 {
    let mut z = seed.wrapping_add(iteration.wrapping_mul(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

// what rollout gives of one
type Rolled = (f64, i32, f64, i32, i32);

// one rollout of a play, as wolges's move_picker rolls one out, by the move
// generator's lean arm, the one arm the wasm carries: its objective (the
// change in spread in points, plus the chance to win weighted as the simmer
// weighs it), the change in spread, and the chance to win, then that change in
// spread in its two parts (in points alone, and the leaves left); its plies
// are the simmer's to read until the next. None where a search of it paused
// (Simmer::search_until)
fn rollout(
    simmer: &mut simmer::Simmer<simmer::DefaultRng, u32, false, false, true>,
    game_config: &game_config::GameConfig,
    (graphs, theirs): (&'_ movegen::Vocab<kwg::Node24>, Option<&mut TheirLexicon>),
    klv: &Klv,
    play: &movegen::Play,
    challenged_off: bool,
) -> Result<Option<Rolled>, String> {
    let game_ended = match theirs {
        Some(theirs) => simmer.simulate_lean_knowing(
            game_config,
            (graphs, &movegen::Vocab::bare(&theirs.kwg.kwg)),
            &mut theirs.generator,
            klv,
            play,
            challenged_off,
        ),
        None if challenged_off => simmer.simulate_lean_challenged_off(game_config, graphs, klv),
        None => simmer.simulate_lean(game_config, graphs, klv, play),
    }
    .map_err(wolges_err)?;
    if simmer.paused() {
        return Ok(None);
    }
    let final_spread = simmer.final_equity_spread().map_err(wolges_err)?;
    let win = (simmer.compute_win_prob(game_ended, final_spread, None)).map_err(wolges_err)?;
    let spread = final_spread
        .checked_sub(simmer.initial_score_spread)
        .ok_or("score overflow")?;
    let (points, leaves) = simmer.final_spread_and_leaves().map_err(wolges_err)?;
    let points = points
        .checked_sub(simmer.initial_score_spread)
        .ok_or("score overflow")?;
    Ok(Some((
        simmer::sim_objective(spread, win, simmer.win_prob_weightage()),
        spread,
        win,
        points,
        leaves,
    )))
}

// a play as a sim holds it: checked and scored, its static equity, and whether
// it was challenged off the board, which makes it a candidate of its own
struct HeldPlay {
    play: movegen::Play,
    static_equity: f64,
    challenged_off: bool,
}

impl HeldPlay {
    fn is(&self, candidate: &SimCandidate) -> bool {
        candidate.play == self.play && candidate.challenged_off == self.challenged_off
    }
}

impl Sim {
    // a play as the sim holds it, checked and scored as play_score checks and
    // scores it, with its static equity: refused only if it is no play on this
    // position. A word the lexicon lacks stands, as a phony no one challenged
    // would. Its bonus adds to its score. Challenged off, it scores nothing.
    // The rack then stays whole, so its static equity is a pass's.
    fn held(&self, sim_play: &SimPlay) -> Result<HeldPlay, String> {
        let (bonus, challenged_off) = match sim_play {
            SimPlay::Play {
                bonus,
                challenged_off,
                ..
            } => (*bonus, *challenged_off),
            SimPlay::Exchange { .. } => (0, false),
        };
        if challenged_off && bonus != 0 {
            return Err("a play challenged off scores nothing, so takes no bonus".into());
        }
        let vocab_view = movegen::Vocab::bare(&self.kwg.kwg);
        let board_snapshot = &movegen::BoardSnapshot::new(
            &self.game_state.board_tiles,
            &self.game_config,
            &vocab_view,
            &self.klv.klv,
        );
        let mut taken = Taken::<PlayScoreRoom>::from(&self.game_config.play_score_rooms)?;
        let ps = &mut taken.ps;
        let play = sim_play.to_play()?;
        let mut play = ps
            .validate_play(board_snapshot, &self.game_state, &play)
            .map_err(|e| e.to_string())?
            .unwrap_or(play);
        let score = if challenged_off {
            0
        } else {
            bonus
                .checked_mul(equity::SCALE)
                .and_then(|bonus| ps.compute_score(board_snapshot, &play).checked_add(bonus))
                .ok_or_else(|| format!("bonus: {bonus} points overflow the score"))?
        };
        if let movegen::Play::Place { score: s, .. } = &mut play {
            *s = equity::Equity::new(score);
        }
        let pass = movegen::Play::Exchange {
            tiles: [][..].into(),
        };
        let equity = ps
            .compute_equity(
                board_snapshot,
                &self.game_state,
                if challenged_off { &pass } else { &play },
                move_filter::LEAVE_SCALE_DENOM,
                score,
            )
            .map_err(wolges_err)?;
        Ok(HeldPlay {
            play,
            static_equity: equity as f64 / equity::SCALE as f64,
            challenged_off,
        })
    }

    // an iteration left midway let go, as its rollouts' searches
    fn drop_midway(&mut self) {
        self.midway = None;
        self.simmer.drop_paused();
        if let Some(arm) = &mut self.random {
            arm.simmer.drop_paused();
        }
    }

    // up to max iterations, until out_of_time says so before one, while a
    // candidate runs; each rolls out every running candidate on the same
    // draws, and with pruning, those behind the leader are pruned as it says.
    // A rollout's searches stop at until (on its clock), and out_of_time is
    // read before each rollout too, the read before an iteration standing for
    // the first it runs, the iteration then left midway, for the next step to
    // go on with
    fn step(
        &mut self,
        max: u64,
        pruning: Option<Pruning>,
        mut out_of_time: impl FnMut() -> bool,
        until: Option<(endgame::Clock, std::time::Duration)>,
    ) -> Result<(u64, SimStop), String> {
        let rack_size = self.game_config.rack_size();
        let turn = usize::from(self.game_state.turn);
        let num_players = usize::from(self.game_config.num_players());
        let mut stepped = 0;
        let memory = self.memory.clone();
        // the rollouts grow within the step's cap
        self.simmer.begin_within(memory.clone(), None);
        self.simmer.search_until(until);
        if let Some(arm) = &mut self.random {
            arm.simmer.search_until(until);
        }
        while stepped < max
            && !self.out_of_memory
            && self.candidates.iter().any(|c| c.state == SimState::Running)
            && !out_of_time()
        {
            let mut rolled_any = false;
            // no room left under the cap: out of memory
            if memory.as_ref().is_some_and(|memory| !memory.has_room(1)) {
                self.out_of_memory = true;
                break;
            }
            let iteration = self.iterations + 1;
            let room = |held: &mut Vec<f64>, first_iter: u64| {
                let more = ((iteration - first_iter) as usize + 1).saturating_sub(held.len());
                if memory.is_some() {
                    endgame::room_in(memory.as_ref(), held, more).is_ok()
                } else {
                    held.try_reserve(more).is_ok()
                }
            };
            if !(self.candidates.iter_mut())
                .filter(|c| c.state == SimState::Running)
                .all(|c| room(&mut c.wins, c.first_iter) && room(&mut c.equities, c.first_iter))
            {
                self.out_of_memory = true;
                break;
            }
            // a running candidate emptying the bag, valued over every rack the
            // opponent can hold once, takes that value each iteration, as
            // wolges's move_picker gives it
            if self.simmer.exact_emptying() {
                let graphs = &movegen::Vocab::bare(&self.kwg.kwg);
                let arms = std::iter::once((&mut self.simmer, &self.pristine))
                    .chain((self.random.as_mut()).map(|arm| (&mut arm.simmer, &arm.pristine)));
                for (simmer, pristine) in arms {
                    for candidate in &self.candidates {
                        if candidate.state != SimState::Running
                            || candidate.challenged_off
                            || !simmer::may_empty(pristine, &candidate.play)
                            || simmer.exact_row(&candidate.play).is_some()
                        {
                            continue;
                        }
                        if rolled_any && out_of_time() {
                            return Ok((stepped, SimStop::Time));
                        }
                        rolled_any = true;
                        let play = &candidate.play;
                        let (game_config, klv) = (&self.game_config, &self.klv.klv);
                        let theirs = &mut self.theirs;
                        // a paused rollout's values are none: its deal is
                        // valued again when the valuation goes on
                        simmer
                            .value_every_deal(game_config, pristine, play, |simmer| {
                                let rolled = rollout(
                                    simmer,
                                    game_config,
                                    (graphs, theirs.as_mut()),
                                    klv,
                                    play,
                                    false,
                                )?;
                                Ok(rolled
                                    .map_or((0.0, 0, 0.0), |(objective, spread, win, _, _)| {
                                        (objective, spread, win)
                                    }))
                            })
                            .map_err(wolges_err)?;
                        // the same candidate's valuation goes on next step
                        if simmer.paused() {
                            return Ok((stepped, SimStop::Time));
                        }
                    }
                }
            }
            let sim_iter = (self.part + 1).wrapping_add(self.parts.wrapping_mul(iteration - 1));
            let stratum = (self.stratified).then(|| move_picker::stratum_at(self.seed, sim_iter));
            let midway = self.midway.take();
            if midway.is_none() {
                self.simmer.restore_prepared(&self.pristine);
                self.simmer.reseed(iteration_seed(self.seed, sim_iter));
                self.simmer.prepare_iteration(stratum).map_err(wolges_err)?;
                self.rows.clear();
                self.played.clear();
            }
            // each rollout's row and plies kept within the cap; an iteration
            // whose rollouts were refused room is out of memory, uncounted
            let mut refused = false;
            let graphs = &movegen::Vocab::bare(&self.kwg.kwg);
            // the candidates with a row (an iteration midway) rolled out
            let rolled = self.rows.len();
            for candidate in (self.candidates.iter())
                .filter(|c| c.state == SimState::Running)
                .skip(rolled)
            {
                if !candidate.challenged_off
                    && let Some(Some(row)) = self.simmer.exact_row(&candidate.play)
                {
                    if endgame::room_in(memory.as_ref(), &mut self.rows, 1).is_err() {
                        refused = true;
                        break;
                    }
                    // its value is the same each iteration, and no rollout
                    // plays a ply
                    self.rows.push((
                        row.objective,
                        row.equity,
                        row.win_rate,
                        row.points,
                        row.leaves,
                        0,
                    ));
                    continue;
                }
                if rolled_any && out_of_time() {
                    self.midway = Some(SimMidway::Rollouts);
                    return Ok((stepped, SimStop::Time));
                }
                rolled_any = true;
                let Some((objective, spread, win, points, leaves)) = rollout(
                    &mut self.simmer,
                    &self.game_config,
                    (graphs, self.theirs.as_mut()),
                    &self.klv.klv,
                    &candidate.play,
                    candidate.challenged_off,
                )?
                else {
                    self.midway = Some(SimMidway::Rollouts);
                    return Ok((stepped, SimStop::Time));
                };
                let played = self.simmer.plies_played();
                let num_plies = self.plies.map_or(played.len(), |p| played.len().min(p));
                if self.simmer.out_of_memory()
                    || endgame::room_in(memory.as_ref(), &mut self.played, num_plies).is_err()
                    || endgame::room_in(memory.as_ref(), &mut self.rows, 1).is_err()
                {
                    refused = true;
                    break;
                }
                self.played.extend_from_slice(&played[..num_plies]);
                self.rows.push((
                    objective,
                    simmer::spread_points(spread),
                    win,
                    simmer::spread_points(points),
                    simmer::spread_points(leaves),
                    num_plies,
                ));
            }
            if !matches!(midway, Some(SimMidway::Random)) {
                self.random_rows.clear();
            }
            if !refused && let Some(arm) = &mut self.random {
                if !matches!(midway, Some(SimMidway::Random)) {
                    arm.simmer.begin_within(memory.clone(), None);
                    arm.simmer.restore_prepared(&arm.pristine);
                    arm.simmer.reseed(iteration_seed(self.seed, sim_iter));
                    arm.simmer.prepare_iteration(stratum).map_err(wolges_err)?;
                }
                let rolled = self.random_rows.len();
                for candidate in (self.candidates.iter_mut())
                    .filter(|c| c.state == SimState::Running)
                    .skip(rolled)
                {
                    if !room(&mut candidate.random_wins, candidate.first_iter)
                        || !room(&mut candidate.random_equities, candidate.first_iter)
                        || endgame::room_in(memory.as_ref(), &mut self.random_rows, 1).is_err()
                    {
                        refused = true;
                        break;
                    }
                    if !candidate.challenged_off
                        && let Some(Some(row)) = arm.simmer.exact_row(&candidate.play)
                    {
                        self.random_rows.push((row.win_rate, row.equity));
                        continue;
                    }
                    if rolled_any && out_of_time() {
                        self.midway = Some(SimMidway::Random);
                        return Ok((stepped, SimStop::Time));
                    }
                    rolled_any = true;
                    let Some((_, spread, win, _, _)) = rollout(
                        &mut arm.simmer,
                        &self.game_config,
                        (graphs, self.theirs.as_mut()),
                        &self.klv.klv,
                        &candidate.play,
                        candidate.challenged_off,
                    )?
                    else {
                        self.midway = Some(SimMidway::Random);
                        return Ok((stepped, SimStop::Time));
                    };
                    if arm.simmer.out_of_memory() {
                        refused = true;
                        break;
                    }
                    self.random_rows.push((win, simmer::spread_points(spread)));
                }
            }
            if refused
                || !(self.candidates.iter_mut())
                    .filter(|c| c.state == SimState::Running)
                    .zip(&self.rows)
                    .all(|(c, row)| {
                        let more = row.5.saturating_sub(c.plies.len());
                        endgame::room_in(memory.as_ref(), &mut c.plies, more).is_ok()
                    })
            {
                self.out_of_memory = true;
                break;
            }
            let mut row = self.rows.iter();
            let mut random_row = self.random_rows.iter();
            let mut at = 0;
            for candidate in &mut self.candidates {
                if candidate.state != SimState::Running {
                    continue;
                }
                let Some(&(objective, equity, win, points, leaves, num_plies)) = row.next() else {
                    break;
                };
                let len = (iteration - candidate.first_iter) as usize;
                candidate.wins.resize(len, f64::NAN);
                candidate.wins.push(win);
                candidate.equities.resize(len, f64::NAN);
                candidate.equities.push(equity);
                if let Some(&(win, equity)) = random_row.next() {
                    candidate.random_wins.resize(len, f64::NAN);
                    candidate.random_wins.push(win);
                    candidate.random_equities.resize(len, f64::NAN);
                    candidate.random_equities.push(equity);
                }
                candidate.take_rolled(
                    (rack_size, turn, num_players),
                    (objective, equity, win, points, leaves),
                    &self.played[at..at + num_plies],
                );
                at += num_plies;
            }
            self.iterations = iteration;
            stepped += 1;
            if let Some(pruning) = &pruning
                && iteration.is_multiple_of(pruning.every)
            {
                prune_behind(&mut self.candidates, pruning.z, pruning.decided);
            }
        }
        let stop = if stepped >= max {
            SimStop::Iterations
        } else if self.out_of_memory {
            SimStop::Memory
        } else if self.candidates.iter().all(|c| c.state != SimState::Running) {
            SimStop::NoneRunning
        } else {
            SimStop::Time
        };
        Ok((stepped, stop))
    }

    // the candidate at `at` rolled out on the iterations the sim ran that it
    // did not (those before it joined, and those it sat out), each on the draws
    // step gives that iteration, so that its rollouts are those of a candidate
    // in the sim from the first: they begin at iteration 1, lined up with every
    // other candidate's. At most max of them, while out_of_time says no: how
    // many it rolled, how many are left, and what stopped it, none where none
    // are left. An iteration left midway is let go
    fn top_up(
        &mut self,
        at: usize,
        max: u64,
        mut out_of_time: impl FnMut() -> bool,
    ) -> Result<(u64, u64, Option<SimStop>), String> {
        self.drop_midway();
        let memory = self.memory.clone();
        let end = self.iterations;
        let rack_size = self.game_config.rack_size();
        let turn = usize::from(self.game_state.turn);
        let num_players = usize::from(self.game_config.num_players());
        let with_random = self.random.is_some();
        let candidate = &mut self.candidates[at];
        let shift = (candidate.first_iter - 1) as usize;
        let want = (candidate.wins.len() + shift).max(end as usize);
        let all = [
            (&mut candidate.wins, true),
            (&mut candidate.equities, true),
            (&mut candidate.random_wins, with_random),
            (&mut candidate.random_equities, with_random),
        ];
        let room = |list: &mut Vec<f64>| {
            let more = want.saturating_sub(list.len());
            if memory.is_some() {
                endgame::room_in(memory.as_ref(), list, more).is_ok()
            } else {
                list.try_reserve(more).is_ok()
            }
        };
        let (mut lists, mut room_for) = (Vec::new(), true);
        for (list, used) in all {
            if used {
                room_for &= room(list);
                lists.push(list);
            }
        }
        if !room_for {
            self.out_of_memory = true;
            return Ok((0, self.missing(at), Some(SimStop::Memory)));
        }
        for list in lists {
            list.resize(want, f64::NAN);
            list.rotate_right(shift);
        }
        candidate.first_iter = 1;
        self.simmer.begin_within(memory.clone(), None);
        self.simmer.search_until(None);
        if let Some(arm) = &mut self.random {
            arm.simmer.search_until(None);
        }
        let graphs = &movegen::Vocab::bare(&self.kwg.kwg);
        // a candidate emptying the bag, valued over every rack the opponent
        // can hold, once, as step values it
        if self.simmer.exact_emptying() && !self.candidates[at].challenged_off {
            let arms = std::iter::once((&mut self.simmer, &self.pristine))
                .chain((self.random.as_mut()).map(|arm| (&mut arm.simmer, &arm.pristine)));
            for (simmer, pristine) in arms {
                let play = &self.candidates[at].play;
                if !simmer::may_empty(pristine, play) || simmer.exact_row(play).is_some() {
                    continue;
                }
                let (game_config, klv) = (&self.game_config, &self.klv.klv);
                let theirs = &mut self.theirs;
                simmer
                    .value_every_deal(game_config, pristine, play, |simmer| {
                        let rolled = rollout(
                            simmer,
                            game_config,
                            (graphs, theirs.as_mut()),
                            klv,
                            play,
                            false,
                        )?;
                        Ok(
                            rolled.map_or((0.0, 0, 0.0), |(objective, spread, win, _, _)| {
                                (objective, spread, win)
                            }),
                        )
                    })
                    .map_err(wolges_err)?;
            }
        }
        let (mut rolled, mut stop) = (0, None);
        for idx in 0..end as usize {
            if !self.candidates[at].wins[idx].is_nan() {
                continue;
            }
            if rolled >= max {
                stop = Some(SimStop::Iterations);
                break;
            }
            if out_of_time() {
                stop = Some(SimStop::Time);
                break;
            }
            let iteration = idx as u64 + 1;
            let sim_iter = (self.part + 1).wrapping_add(self.parts.wrapping_mul(iteration - 1));
            let stratum = (self.stratified).then(|| move_picker::stratum_at(self.seed, sim_iter));
            self.simmer.restore_prepared(&self.pristine);
            self.simmer.reseed(iteration_seed(self.seed, sim_iter));
            self.simmer.prepare_iteration(stratum).map_err(wolges_err)?;
            let candidate = &mut self.candidates[at];
            let exact = if candidate.challenged_off {
                None
            } else {
                self.simmer.exact_row(&candidate.play).flatten()
            };
            let (objective, equity, win, points, leaves, num_plies) = match exact {
                Some(row) => (
                    row.objective,
                    row.equity,
                    row.win_rate,
                    row.points,
                    row.leaves,
                    0,
                ),
                None => {
                    let Some((objective, spread, win, points, leaves)) = rollout(
                        &mut self.simmer,
                        &self.game_config,
                        (graphs, self.theirs.as_mut()),
                        &self.klv.klv,
                        &candidate.play,
                        candidate.challenged_off,
                    )?
                    else {
                        return Err("a rollout stopped with no time to stop it".into());
                    };
                    let played = self.simmer.plies_played();
                    let num_plies = self.plies.map_or(played.len(), |p| played.len().min(p));
                    (
                        objective,
                        simmer::spread_points(spread),
                        win,
                        simmer::spread_points(points),
                        simmer::spread_points(leaves),
                        num_plies,
                    )
                }
            };
            let more = num_plies.saturating_sub(candidate.plies.len());
            let refused = self.simmer.out_of_memory()
                || endgame::room_in(memory.as_ref(), &mut candidate.plies, more).is_err();
            if refused {
                self.out_of_memory = true;
                stop = Some(SimStop::Memory);
                break;
            }
            if let Some(arm) = &mut self.random {
                arm.simmer.begin_within(memory.clone(), None);
                arm.simmer.restore_prepared(&arm.pristine);
                arm.simmer.reseed(iteration_seed(self.seed, sim_iter));
                arm.simmer.prepare_iteration(stratum).map_err(wolges_err)?;
                let exact = if candidate.challenged_off {
                    None
                } else {
                    arm.simmer.exact_row(&candidate.play).flatten()
                };
                let (win, equity) = match exact {
                    Some(row) => (row.win_rate, row.equity),
                    None => {
                        let Some((_, spread, win, _, _)) = rollout(
                            &mut arm.simmer,
                            &self.game_config,
                            (graphs, self.theirs.as_mut()),
                            &self.klv.klv,
                            &candidate.play,
                            candidate.challenged_off,
                        )?
                        else {
                            return Err("a rollout stopped with no time to stop it".into());
                        };
                        (win, simmer::spread_points(spread))
                    }
                };
                if arm.simmer.out_of_memory() {
                    self.out_of_memory = true;
                    stop = Some(SimStop::Memory);
                    break;
                }
                candidate.random_wins[idx] = win;
                candidate.random_equities[idx] = equity;
            }
            candidate.wins[idx] = win;
            candidate.equities[idx] = equity;
            let played = &self.simmer.plies_played()[..num_plies];
            candidate.take_rolled(
                (rack_size, turn, num_players),
                (objective, equity, win, points, leaves),
                played,
            );
            rolled += 1;
        }
        // the chance to win and equity statistics, taken again in iteration
        // order as a candidate in the sim from the first has them
        let candidate = &mut self.candidates[at];
        candidate.win = stats::Stats::new();
        candidate.equity = stats::Stats::new();
        for (&win, &equity) in candidate.wins.iter().zip(&candidate.equities) {
            if !win.is_nan() {
                candidate.win.update(win);
                candidate.equity.update(equity);
            }
        }
        Ok((rolled, self.missing(at), stop))
    }

    // how many of the sim's iterations the candidate at `at` was not rolled
    // out on
    fn missing(&self, at: usize) -> u64 {
        let candidate = &self.candidates[at];
        let held = (candidate.wins.iter()).filter(|win| !win.is_nan()).count();
        self.iterations.saturating_sub(held as u64)
    }

    fn report(
        &self,
        (stepped, stop): (u64, SimStop),
        (against, prune_z): (Option<usize>, Option<f64>),
        compact: bool,
    ) -> SimReport<'_> {
        let weight = self.simmer.win_prob_weightage();
        // prune_z split over the candidates rolled out by both arms, as
        // sim_compare splits it over the candidates it compares
        let noise_z = (prune_z.filter(|_| self.random.is_some())).map(|z| {
            let changed = (self.candidates.iter())
                .filter(|c| {
                    let wins = (&c.wins, &c.random_wins);
                    let diff =
                        move_picker::paired_difference(wins.0, c.first_iter, wins.1, c.first_iter);
                    diff.count() > 0.0
                })
                .count();
            move_picker::z_among(z, changed)
        });
        let other = against.and_then(|i| self.candidates.get(i));
        // every ply of the sim's is reported, one no rollout has reached yet
        // as an empty one; a sim to the game's end, every ply a rollout
        // reached
        let listed = self.plies.unwrap_or_else(|| {
            (self.candidates.iter())
                .map(|c| c.plies.len())
                .max()
                .unwrap_or(0)
        });
        let running = || (self.candidates.iter()).filter(|c| c.state == SimState::Running);
        let exact_wanted = |c: &&SimCandidate| {
            self.simmer.exact_emptying()
                && !c.challenged_off
                && simmer::may_empty(&self.pristine, &c.play)
        };
        let (exact_deals_done, exact_deals_total) = self.simmer.exact_progress().unwrap_or((0, 0));
        let progress = SimProgress {
            exact_candidates_done: running()
                .filter(exact_wanted)
                .filter(|c| self.simmer.exact_row(&c.play).is_some())
                .count() as u64,
            exact_candidates_total: running().filter(exact_wanted).count() as u64,
            exact_deals_done: exact_deals_done as u64,
            exact_deals_total: exact_deals_total as u64,
            rollouts_done: match self.midway {
                Some(SimMidway::Rollouts) => self.rows.len() as u64,
                Some(SimMidway::Random) => running().count() as u64,
                None => 0,
            },
            rollouts_total: running().count() as u64,
        };
        SimReport {
            iterations: self.iterations,
            out_of_memory: self.out_of_memory,
            stepped,
            stopped: stop.name(),
            noise_z,
            progress,
            candidates: SimCandidatesJson {
                candidates: &self.candidates,
                simmer: &self.simmer,
                compact,
                listed,
                weight,
                other,
                turn: usize::from(self.game_state.turn),
                num_players: usize::from(self.game_config.num_players()),
                random: self.random.is_some(),
                noise_z,
            },
        }
    }
}

// a sim's candidates as SimCandidateReport writes each, each written from
// where the sim holds it; other: the candidate compared against
struct SimCandidatesJson<'a> {
    candidates: &'a [SimCandidate],
    simmer: &'a simmer::Simmer<simmer::DefaultRng, u32, false, false, true>,
    compact: bool,
    listed: usize,
    weight: f64,
    other: Option<&'a SimCandidate>,
    turn: usize, // the player to move
    num_players: usize,
    random: bool, // the sim has a random arm
    noise_z: Option<f64>,
}

impl serde::Serialize for SimCandidatesJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.candidates.iter().map(|c| {
            // valued over every rack the opponent can hold, where it was
            let exact = (!c.challenged_off)
                .then(|| self.simmer.exact_row(&c.play))
                .flatten()
                .flatten();
            // the paired differences' count, mean, and its standard error
            let paired = |mine: &[f64], random: &[f64]| {
                let diff = move_picker::paired_difference(mine, c.first_iter, random, c.first_iter);
                let n = diff.count();
                let error = if n > 0.0 {
                    (diff.variance() / n).sqrt()
                } else {
                    0.0
                };
                (n as u64, diff.mean(), error)
            };
            SimCandidateReport {
                change: self.random.then(|| {
                    let (n, equity, equity_se) = paired(&c.equities, &c.random_equities);
                    let (_, win, win_se) = paired(&c.wins, &c.random_wins);
                    SimChangeFromRandom {
                        n,
                        equity,
                        equity_se,
                        win,
                        win_se,
                        z: if win_se > 0.0 { win / win_se } else { 0.0 },
                        beyond: win_se > 0.0
                            && self
                                .noise_z
                                .is_some_and(|noise_z| (win / win_se).abs() > noise_z),
                    }
                }),
                exact: exact.is_some(),
                deals: exact.map_or(0, |row| row.deals as u64),
                lost: exact.map_or(0, |row| row.lost as u64),
                tied: exact.map_or(0, |row| row.tied as u64),
                id: c.id.filter(|_| self.compact),
                static_equity: c.id.filter(|_| self.compact).map(|_| c.static_equity),
                play: (!self.compact || c.id.is_none()).then(|| kibitzer::JsonPlayRefWithEquity {
                    equity: c.static_equity,
                    play: (&c.play).into(),
                }),
                challenged_off: c.challenged_off,
                state: c.state.name(),
                pinned: c.pinned,
                n: c.objective.count() as u64,
                win: (&c.win).into(),
                equity: (&c.equity).into(),
                spread: (&c.spread).into(),
                leaves: (&c.leaves).into(),
                objective: (&c.objective).into(),
                plies: SimPliesJson {
                    plies: &c.plies,
                    listed: self.listed,
                    turn: self.turn,
                    num_players: self.num_players,
                },
                against: self.other.map(|other| {
                    let less = |mine: &[f64], others: &[f64]| -> SimCountedStat {
                        (&move_picker::paired_difference(
                            mine,
                            c.first_iter,
                            others,
                            other.first_iter,
                        ))
                            .into()
                    };
                    SimAgainst {
                        win: less(&c.wins, &other.wins),
                        equity: less(&c.equities, &other.equities),
                        objective: (&move_picker::paired_difference_of(
                            objectives(c, self.weight),
                            objectives(other, self.weight),
                        ))
                            .into(),
                    }
                }),
            }
        }))
    }
}

// a candidate's first listed plies as SimPlyReport writes each, one no rollout
// has reached yet as an empty one
struct SimPliesJson<'a> {
    plies: &'a [SimPly],
    listed: usize,
    turn: usize,
    num_players: usize,
}

// the player that plays a candidate's ply i, the first after the candidate's,
// the players taking turns in order from the one to move
fn ply_player(turn: usize, num_players: usize, i: usize) -> usize {
    (turn + 1 + i) % num_players
}

impl serde::Serialize for SimPliesJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let unreached = SimPly::default();
        serializer.collect_seq(
            (0..self.listed)
                .map(|i| (i, self.plies.get(i).unwrap_or(&unreached)))
                .map(|(i, ply)| SimPlyReport {
                    n: ply.score.count() as u64,
                    score: (&ply.score).into(),
                    bingo: ply.bingo.mean(),
                    player: ply_player(self.turn, self.num_players, i),
                    lead: (&ply.lead).into(),
                }),
        )
    }
}

// how a chance to win has its game: won, lost, or still open
#[derive(PartialEq, Debug)]
enum Outcome {
    Won,
    Lost,
    Open,
}

// a chance to win within decided of 1 has its game won, within it of 0 lost
fn outcome(win: f64, decided: f64) -> Outcome {
    if win >= 1.0 - decided {
        Outcome::Won
    } else if win <= decided {
        Outcome::Lost
    } else {
        Outcome::Open
    }
}

// the running candidate a page sorting by the chance to win lists first: if
// any game is won, the won one of the highest equity; if every game is lost,
// the one of the highest equity; else the one of the highest chance to win
fn leader(candidates: &[SimCandidate], decided: f64) -> Option<&SimCandidate> {
    let running = || (candidates.iter()).filter(|c| c.state == SimState::Running);
    let by_equity =
        |a: &&SimCandidate, b: &&SimCandidate| a.equity.mean().total_cmp(&b.equity.mean());
    let won = |c: &&SimCandidate| outcome(c.win.mean(), decided) == Outcome::Won;
    if running().any(|c| won(&c)) {
        running().filter(won).max_by(by_equity)
    } else if running().all(|c| outcome(c.win.mean(), decided) == Outcome::Lost) {
        running().max_by(by_equity)
    } else {
        running().max_by(|a, b| a.win.mean().total_cmp(&b.win.mean()))
    }
}

// whether a candidate is compared with the leader by equity: when both games
// are won, or both lost, the chance to win cannot tell them apart
fn by_equity(win: f64, lead_win: f64, decided: f64) -> bool {
    let mine = outcome(win, decided);
    mine != Outcome::Open && mine == outcome(lead_win, decided)
}

// the running candidates behind the leader on the iterations both ran, pruned:
// behind by the chance to win, or, where the chance to win cannot tell them
// apart, by equity, each as wolges's move picker tells a candidate behind
fn prune_behind(candidates: &mut [SimCandidate], z: f64, decided: f64) {
    let Some(lead) = leader(candidates, decided) else {
        return;
    };
    let running = (candidates.iter())
        .filter(|c| c.state == SimState::Running)
        .count();
    let z = move_picker::z_among(z, running);
    let behind = (candidates.iter())
        .map(|c| {
            let (mine, leads) = if by_equity(c.win.mean(), lead.win.mean(), decided) {
                (&c.equities, &lead.equities)
            } else {
                (&c.wins, &lead.wins)
            };
            c.state == SimState::Running
                && !c.pinned
                && move_picker::behind_paired(mine, c.first_iter, leads, lead.first_iter, z)
        })
        .collect::<Vec<_>>();
    for (candidate, behind) in candidates.iter_mut().zip(behind) {
        if behind {
            candidate.state = SimState::Pruned;
        }
    }
}

// a candidate's objective on each iteration from its first, as its rollout
// made it: its equity plus its chance to win at the sim's weight (NaN where it
// sat one out), read one at a time as move_picker::paired_difference_of reads
// it
fn objectives(candidate: &SimCandidate, weight: f64) -> (impl Fn(usize) -> f64 + '_, usize, u64) {
    (
        move |i| candidate.equities[i] + candidate.wins[i] * weight,
        candidate.equities.len().min(candidate.wins.len()),
        candidate.first_iter,
    )
}

// a statistic's mean and sample variance (0 under two samples), with the
// candidate's n enough to merge sims' results: pooled, n is the sum, the mean
// the n-weighted mean, and the variance as Chan's parallel algorithm has it
#[derive(serde::Serialize)]
struct SimStat {
    mean: f64,
    variance: f64,
}

impl From<&stats::Stats> for SimStat {
    fn from(stats: &stats::Stats) -> Self {
        Self {
            mean: stats.mean(),
            variance: stats.variance(),
        }
    }
}

// a statistic over fewer samples than the candidate's rollouts, with its own n
#[derive(serde::Serialize)]
struct SimCountedStat {
    n: u64,
    mean: f64,
    variance: f64,
}

impl From<&stats::Stats> for SimCountedStat {
    fn from(stats: &stats::Stats) -> Self {
        Self {
            n: stats.count() as u64,
            mean: stats.mean(),
            variance: stats.variance(),
        }
    }
}

// a ply of a candidate's rollouts: how many reached it, the score made on it
// (points), the share of them whose play took a whole rack, the player that
// plays it, and the mover's lead from the candidate on through it (points)
#[derive(serde::Serialize)]
struct SimPlyReport {
    n: u64,
    score: SimStat,
    bingo: f64,
    player: usize,
    lead: SimStat,
}

// a candidate less the play compared against, on the iterations both ran: in
// the chance to win, in equity, and in objective
#[derive(serde::Serialize)]
struct SimAgainst {
    win: SimCountedStat,
    equity: SimCountedStat,
    objective: SimCountedStat,
}

// a candidate: its play as analyze lists one (its score recounted, its equity
// the static one), whether it was challenged off (said only when it was),
// where it stands, and its rollouts: their number, chance to win, equity (the
// change in spread in points, the leaves left counted), that equity's two
// parts (spread, the change in spread in points alone; leaves, the mover's
// leave left less the opponent's), objective, and plies (the first the
// opponent's reply); with a play to compare against, itself less that play
#[derive(serde::Serialize)]
struct SimCandidateReport<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    static_equity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    play: Option<kibitzer::JsonPlayRefWithEquity<'a>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    challenged_off: bool,
    state: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pinned: bool,
    n: u64,
    win: SimStat,
    equity: SimStat,
    spread: SimStat,
    leaves: SimStat,
    objective: SimStat,
    plies: SimPliesJson<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    against: Option<SimAgainst>,
    exact: bool, // valued over every deal (exact_emptying)
    deals: u64,
    lost: u64,
    tied: u64,
    change: Option<SimChangeFromRandom>, // less the random arm's, paired
}

// a candidate's equity and chance to win, the sim's less the random arm's on
// the n iterations both rolled it out: each the mean of the paired differences
// and its standard error, z, the change in the chance to win over its standard
// error (0 where that error is 0), and whether z is past the step's noise_z
// either way
#[derive(serde::Serialize)]
struct SimChangeFromRandom {
    n: u64,
    equity: f64,
    equity_se: f64,
    win: f64,
    win_se: f64,
    z: f64,
    beyond: bool,
}

// what stopped a sim's step: its iterations were all done, its time was up,
// the sim ran out of memory, or no candidate was left running
enum SimStop {
    Iterations,
    Time,
    Memory,
    NoneRunning,
}

impl SimStop {
    fn name(&self) -> &'static str {
        match self {
            Self::Iterations => "iterations",
            Self::Time => "time",
            Self::Memory => "memory",
            Self::NoneRunning => "none running",
        }
    }
}

// sim_step's answer: the sim's iterations in all and in this step, what
// stopped the step, the step's prune_z split over the candidates with a change from the random arm (none
// without one), and its candidates in the order they joined
#[derive(serde::Serialize)]
struct SimReport<'a> {
    iterations: u64,
    stepped: u64,
    stopped: &'static str,
    noise_z: Option<f64>,
    progress: SimProgress,
    candidates: SimCandidatesJson<'a>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    out_of_memory: bool,
}

// how far a step got where it finished no iteration: the candidates whose
// every deal is valued of those that may empty the bag (exact_emptying), the
// deals valued of the candidate in the middle of them, and the rollouts done of
// those the running candidates take in the iteration the step stopped in
#[derive(serde::Serialize)]
struct SimProgress {
    exact_candidates_done: u64,
    exact_candidates_total: u64,
    exact_deals_done: u64,
    exact_deals_total: u64,
    rollouts_done: u64,
    rollouts_total: u64,
}

// a new sim's handle
#[wasm_bindgen]
pub fn sim_new(req_str: String) -> Result<u32, JsValue> {
    Ok(do_sim_new(&req_str)?)
}

fn do_sim_new(req_str: &str) -> Result<u32, String> {
    let req = serde_json::from_str::<SimNewRequest>(req_str).map_err(err_to_str)?;
    let policy = rollout_policy(&req)?;
    // the random arm's own, alike
    let random_policy = (req.compare_random)
        .then(|| rollout_policy(&req))
        .transpose()?;
    let Tables {
        kwg,
        klv,
        game_config,
    } = tables(&req.lexicon, &req.leave, &req.rules)?;
    let num_players = game_config.num_players() as usize;
    let rack_size = game_config.rack_size() as usize;
    if req.part >= req.parts {
        return Err(format!(
            "part: must be >= 0 and < parts={}, found {}",
            req.parts, req.part
        ));
    }
    if req.rack.len() > rack_size {
        return Err(format!(
            "rack: max {rack_size} tiles, found {} tiles",
            req.rack.len()
        ));
    }
    let turn = req.turn as usize;
    if turn >= num_players {
        return Err(format!(
            "turn: must be >= 0 and < {num_players}, found {turn}"
        ));
    }
    if req.scores.len() != num_players {
        return Err(format!(
            "scores: length must be {num_players}, found {}",
            req.scores.len()
        ));
    }
    // a request's scores are points; the game keeps millipoints
    let scores = (req.scores.iter())
        .map(|&points| points.checked_mul(equity::SCALE))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| {
            format!(
                "scores: each must be within {} points, found [{}]",
                i32::MAX / equity::SCALE,
                error::Joined(&req.scores, ", ")
            )
        })?;

    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &req.rack, &req.board_tiles)
        .map_err(wolges_err)?;
    let shortlist = shortlist::attach(
        req.shortlist,
        &req.rules,
        &kwg,
        &kibitzer.board_tiles,
        &req.rack,
    )?;
    // the player to move holds its rack, and the others are dealt in turn from
    // the tiles unseen, a full rack each while enough are left
    let mut left = (kibitzer.available_tally.iter())
        .map(|&count| count as usize)
        .sum::<usize>();
    let rack_sizes = (0..num_players)
        .map(|i| {
            if i == turn {
                req.rack.len()
            } else {
                let dealt = rack_size.min(left);
                left -= dealt;
                dealt
            }
        })
        .collect::<Vec<_>>();
    // the tiles known to be on the opponent's rack, or the leaves it may hold:
    // each iteration puts them there first (a leave chosen by its weight) and
    // deals the rest of it from the tiles unseen
    let opponent = (turn + 1) % num_players;
    let (known, inferred) = match opponent_leaves(
        (req.known, req.kept, req.inferred),
        rack_sizes[opponent],
        &kibitzer.available_tally,
    )? {
        OpponentLeaves::Listed(known) => (known, None),
        OpponentLeaves::Inferred(inferred) => (Vec::new(), Some(inferred)),
    };

    // the bag in tile order and the other players dealt from it as it lies, so
    // that a seed is all that makes a sim's draws
    let mut game_state = game_state::GameState::new(&game_config);
    game_state.turn = req.turn;
    game_state.zero_turns = req.zero_turns;
    game_state.pass_turns = req.pass_turns;
    game_state
        .board_tiles
        .copy_from_slice(&kibitzer.board_tiles);
    game_state.players[turn].rack.extend_from_slice(&req.rack);
    game_state.bag.set_from_iter(
        (0u8..)
            .zip(kibitzer.available_tally.iter())
            .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize)),
    );
    for i in 0..num_players {
        game_state.players[i].score = equity::Equity::new(scores[i]);
        if i != turn {
            game_state
                .bag
                .replenish(&mut game_state.players[i].rack, rack_sizes[i], i);
        }
    }

    // a mover known to hold the rack given, short of a full rack while the
    // tiles unseen allow, holds it, the rest of it drawn on each iteration; its
    // plays are still of the rack given
    let short = !req.rack_whole && req.rack.len() < rack_size && left > 0;
    if short {
        game_state
            .bag
            .replenish(&mut game_state.players[turn].rack, rack_size, turn);
    }
    let mover_held =
        short.then(|| simmer::KeptLeaves::listed(turn as u8, &[(req.rack.clone(), 1.0)]));

    let memory = sim_memory(req.max_memory_mb)?;
    let blanks_on_board = (game_state.board_tiles.iter())
        .filter(|&&tile| tile & 0x80 != 0)
        .count();
    let kwg = if !req.pruned
        && move_picker::late_graph_pays(
            game_state.bag.len(),
            blanks_on_board < game_config.alphabet().freq(0) as usize,
            u64::MAX,
            1,
        ) {
        match &memory {
            None => late_kwg(
                &req.lexicon,
                &req.rules,
                &game_config,
                &game_state.board_tiles,
                &kwg,
            )?,
            // under a cap, pruned within it, not held for later sims, and the
            // lexicon's own where it has not room (the late graph is for speed
            // alone)
            Some(memory) => {
                match pruned_graph_within(&game_config, &game_state.board_tiles, &kwg, memory)? {
                    Some(graph) => std::sync::Arc::new(CachedKwg::new(graph)),
                    None => kwg,
                }
            }
        }
    } else {
        kwg
    };
    let seed = req
        .seed
        .unwrap_or_else(|| RNG.with(|rng| rng.borrow_mut().next_u64()));
    let mut simmer =
        simmer::Simmer::with_generator(&game_config, game_config.own_generator()?, policy)
            .map_err(wolges_err)?;
    let packed = (inferred.map(|inferred| simmer::KeptLeaves {
        player: opponent as u8,
        leaves: inferred.leaves,
        racks: inferred.racks,
    }))
    .into_iter()
    .chain(mover_held.iter().cloned())
    .collect::<Vec<_>>();
    simmer
        .prepare(
            &game_config,
            &game_state,
            &simmer::SimChoices {
                num_sim_plies: req.plies.unwrap_or(usize::MAX),
                report_win_prob: true,
                kept_leaves: &known,
                packed: &packed,
                opponents_pass: req.opponents_pass,
            },
        )
        .map_err(wolges_err)?;
    let pristine = simmer.prepared_state().clone();
    // the arm whose opponent holds a random rack: prepared as the sim is, but
    // with nothing known or kept of the opponent's rack
    let random = if let Some(random_policy) = random_policy {
        let mut arm = simmer::Simmer::with_generator(
            &game_config,
            game_config.own_generator()?,
            random_policy,
        )
        .map_err(wolges_err)?;
        arm.prepare(
            &game_config,
            &game_state,
            &simmer::SimChoices {
                num_sim_plies: req.plies.unwrap_or(usize::MAX),
                report_win_prob: true,
                kept_leaves: &[],
                packed: mover_held.as_slice(),
                opponents_pass: req.opponents_pass,
            },
        )
        .map_err(wolges_err)?;
        let pristine = arm.prepared_state().clone();
        Some(RandomArm {
            simmer: arm,
            pristine,
        })
    } else {
        None
    };
    // the lexicon the opponent knows: the sim's graph pruned for the board,
    // without the words it does not know
    let theirs = if req.opponent_unknown.is_empty() {
        None
    } else {
        // the words taken as given: one the lexicon lacks matches nothing
        let unknown = (req.opponent_unknown.iter())
            .map(|word| word[..].into())
            .collect::<Vec<bites::Bites>>();
        let empty_klv = Klv::empty().map_err(wolges_err)?;
        let (mut words, mut builder) = (Vec::new(), build::Builder::default());
        let bytes = prune::pruned_bytes_without(
            &mut *game_config.lend()?,
            &movegen::BoardSnapshot::new(
                &game_state.board_tiles,
                &game_config,
                &movegen::Vocab::bare(&kwg.kwg),
                &empty_klv,
            ),
            memory.as_ref(),
            &mut words,
            &mut builder,
            &unknown,
        )
        .map_err(wolges_err)?
        .ok_or(OUT_OF_MEMORY)?;
        let mut graph = kwg::Kwg(Vec::new());
        if endgame::room_in(memory.as_ref(), &mut graph.0, (bytes.len() / 4).max(2)).is_err() {
            return Err(OUT_OF_MEMORY.into());
        }
        graph.refill_from_bytes(bytes).map_err(wolges_err)?;
        Some(TheirLexicon {
            kwg: std::sync::Arc::new(CachedKwg::new(graph)),
            generator: game_config.own_generator()?,
        })
    };
    if short {
        let mover = &mut game_state.players[turn].rack;
        game_state.bag.return_tiles(&mover[req.rack.len()..]);
        mover.truncate(req.rack.len());
    }
    let sim = Sim {
        shortlist,
        game_config,
        kwg,
        klv,
        game_state,
        simmer,
        pristine,
        plies: req.plies,
        seed,
        part: req.part,
        parts: req.parts,
        iterations: 0,
        candidates: Vec::new(),
        out_of_memory: false,
        rows: Vec::new(),
        played: Vec::new(),
        memory,
        theirs,
        random,
        random_rows: Vec::new(),
        midway: None,
        stratified: req.stratified,
    };

    let mut sims = SIMS.lock().map_err(err_to_str)?;
    let handle = sims.made.checked_add(1).ok_or("too many sims made")?;
    sims.made = handle;
    sims.live.insert(handle, sim);
    Ok(handle)
}

// tiles known to be on the opponent's rack (a request's field what): no more
// than that rack holds, all among the tiles unseen (a tally)
fn check_known(
    what: &str,
    known: &[u8],
    opponent_rack: usize,
    unseen: &[u8],
) -> Result<(), String> {
    if known.len() > opponent_rack {
        return Err(format!(
            "{what}: {} tiles, but the opponent's rack holds {opponent_rack}",
            known.len(),
        ));
    }
    let mut unseen = unseen.to_vec();
    for &tile in known {
        match unseen.get_mut(tile as usize) {
            Some(count) if *count > 0 => *count -= 1,
            _ => {
                return Err(format!(
                    "{what}: [{}] are not all among the tiles unseen",
                    error::Joined(known, ", ")
                ));
            }
        }
    }
    Ok(())
}

fn holds_known(leave: &[u8], known: &[u8], left: &mut Vec<u8>) -> bool {
    left.clear();
    left.extend_from_slice(leave);
    known
        .iter()
        .all(|tile| match left.iter().position(|t| t == tile) {
            Some(at) => {
                left.swap_remove(at);
                true
            }
            None => false,
        })
}

// the leaves the opponent may hold, weighted, from a request's known tiles
// (one leave, certain), its kept leaves (as infer answers them), or both (the
// kept leaves holding the known tiles); each leave checked as known tiles are,
// each weight 0 or more, and the weights summing to a number above 0 (a sim
// draws a leave from 0 up to their sum)
fn kept_leaves_of(
    known: Vec<u8>,
    kept: Vec<WeightedLeave>,
    opponent_rack: usize,
    unseen: &[u8],
) -> Result<Vec<(Vec<u8>, f64)>, String> {
    if !known.is_empty() {
        check_known("known", &known, opponent_rack, unseen)?;
        if kept.is_empty() {
            return Ok(vec![(known, 1.0)]);
        }
    }
    let mut leaves = Vec::with_capacity(kept.len());
    let mut left = Vec::new();
    for (i, leave) in kept.into_iter().enumerate() {
        let what = format!("kept[{i}]");
        if leave.weight < 0.0 {
            return Err(format!("{what}: weight must be 0 or more"));
        }
        check_known(&what, &leave.tiles, opponent_rack, unseen)?;
        if holds_known(&leave.tiles, &known, &mut left) {
            leaves.push((leave.tiles, leave.weight));
        }
    }
    if !known.is_empty() && leaves.iter().all(|(_, weight)| *weight == 0.0) {
        return Ok(vec![(known, 1.0)]);
    }
    let total = leaves.iter().map(|(_, weight)| weight).sum::<f64>();
    if !leaves.is_empty() && !(total > 0.0 && total.is_finite()) {
        return Err("kept: weights must sum to a finite number above 0".into());
    }
    Ok(leaves)
}

// what the opponent may hold: a list (kept_leaves_of's), or an inference's
// leaves and, after an exchange, its racks, shared with it
enum OpponentLeaves {
    Listed(Vec<(Vec<u8>, f64)>),
    Inferred(Inferred),
}

// what the opponent may hold from a request's known tiles, its kept leaves, or
// an inference (by infer's handle), never two of them; an inference's leaves
// checked as known tiles are, none of them copied, and an exchange's racks
// checked as drawn from these tiles unseen (with known tiles, those racks that
// hold them, a copy of the weights with the rest weighing 0)
fn opponent_leaves(
    (known, kept, inferred): (Vec<u8>, Vec<WeightedLeave>, Option<u32>),
    opponent_rack: usize,
    unseen: &[u8],
) -> Result<OpponentLeaves, String> {
    let Some(handle) = inferred else {
        return Ok(OpponentLeaves::Listed(kept_leaves_of(
            known,
            kept,
            opponent_rack,
            unseen,
        )?));
    };
    if !kept.is_empty() {
        return Err("kept, inferred: give one or the other".into());
    }
    let inferred = (INFERENCES.lock().map_err(err_to_str)?.live.get(&handle))
        .cloned()
        .ok_or_else(|| format!("inferred: {}", no_inference(handle)))?;
    if let Some(racks) = &inferred.racks
        && (racks.pool() != unseen || racks.rack_size() != opponent_rack)
    {
        return Err(format!(
            "inferred: inference {handle}'s racks are of other tiles unseen or another rack's size"
        ));
    }
    let leaves = &inferred.leaves;
    let mut left = vec![0u8; unseen.len()];
    for i in 0..leaves.len() {
        let leave = leaves.leave(i);
        if leave.len() > opponent_rack {
            return Err(format!(
                "inferred: leave {i} has {} tiles, but the opponent's rack holds {opponent_rack}",
                leave.len()
            ));
        }
        left.copy_from_slice(unseen);
        for &tile in leave {
            match left.get_mut(tile as usize) {
                Some(count) if *count > 0 => *count -= 1,
                _ => {
                    return Err(format!(
                        "inferred: leave {i}, [{}], is not all among the tiles unseen",
                        error::Joined(leave, ", ")
                    ));
                }
            }
        }
    }
    if known.is_empty() {
        return Ok(OpponentLeaves::Inferred(inferred));
    }
    check_known("known", &known, opponent_rack, unseen)?;
    if let Some(racks) = &inferred.racks {
        let mut want = vec![0u8; unseen.len()];
        for &tile in &known {
            want[tile as usize] += 1;
        }
        let mut weights = Vec::new();
        weights
            .try_reserve_exact(racks.weights().len())
            .map_err(|_| OUT_OF_MEMORY)?;
        weights.extend_from_slice(racks.weights());
        let mut any = false;
        racks.each_rack(|i, counts, _| {
            if counts.iter().zip(&want).all(|(&have, &need)| have >= need) {
                any = true;
            } else {
                weights[i] = 0.0;
            }
        });
        if !any {
            return Ok(OpponentLeaves::Listed(vec![(known, 1.0)]));
        }
        let held = infer::ExchangeRacks::from_weights(racks.pool(), racks.rack_size(), weights)
            .map_err(|e| format!("inferred: {e}"))?;
        return Ok(OpponentLeaves::Inferred(Inferred {
            leaves: inferred.leaves,
            racks: Some(std::sync::Arc::new(held)),
            read_for: inferred.read_for,
        }));
    }
    let mut left = Vec::new();
    let held = (0..leaves.len())
        .filter(|&i| leaves.weight(i) > 0.0 && holds_known(leaves.leave(i), &known, &mut left))
        .map(|i| (leaves.leave(i).to_vec(), leaves.weight(i)))
        .collect::<Vec<_>>();
    if held.is_empty() {
        return Ok(OpponentLeaves::Listed(vec![(known, 1.0)]));
    }
    Ok(OpponentLeaves::Listed(held))
}

// threats: what the opponent may play next, by score alone (no leave is read).
// A board, lexicon and rules as analyze takes them; the tiles unseen as unseen
// (a count each tile) or as the rack of the one who watches, not both; what
// the opponent holds as sim_new takes it (one of known, kept (or leaves), and
// inferred; none: a rack's tiles, or all unseen when fewer, dealt from the
// tiles unseen); count, how many best plays to list (none: all); ms, a time to
// run, listing included (none: no limit; threats_new ignores it); seed, for
// the racks drawn when ms runs out; square, [row, col], to list only the plays
// placing a tile there. The tiles the watcher would draw stay unseen, so a
// board with a play on it asks after it.
#[derive(serde::Deserialize)]
struct ThreatsRequest {
    rack: Vec<u8>,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    rules: String,
    #[serde(deserialize_with = "nullable")]
    unseen: Option<Vec<u8>>,
    known: Vec<u8>,
    #[serde(alias = "leaves")]
    kept: Vec<WeightedLeave>,
    #[serde(deserialize_with = "nullable")]
    inferred: Option<u32>,
    #[serde(deserialize_with = "nullable")]
    count: Option<usize>,
    #[serde(deserialize_with = "nullable")]
    ms: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    seed: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    square: Option<[usize; 2]>,
}

// a play the opponent may make as analyze gives one (its score in points).
// tiles: the tiles it places in tile order (0 for a blank). chance: the chance
// the opponent's rack holds them.
#[derive(serde::Serialize)]
struct ThreatPlay<'a> {
    #[serde(flatten)]
    play: kibitzer::JsonPlayRef<'a>,
    tiles: &'a [u8],
    chance: f64,
}

// an empty square. best: the best score in points of a play placing a tile on
// it (0 if none does). chance: the chance the opponent holds a play that does
// and scores that much. expected: the expected score in points of the
// opponent's best play placing a tile on it (a rack with none scores 0).
// reach: the chance the opponent holds any play placing a tile on it.
#[derive(serde::Serialize)]
struct ThreatSquare {
    best: i32,
    chance: f64,
    expected: f64,
    reach: f64,
}

// what the opponent may play, by its rack's chance of holding the tiles.
// exact: false when ms ran out before every rack was counted, every chance and
// expected score then the likeliest racks' exact sums plus an unbiased
// estimate of the rest's from racks drawn among them. plays: the best first
// (those alike in score in placement order).
#[derive(serde::Serialize)]
struct ThreatsAnswer<'a> {
    racks: usize,       // how many distinct racks it may hold
    count: u64,         // how many plays it may make of the tiles unseen
    expected_best: f64, // its best play's expected score (0 with no play)
    bingo: Option<f64>, // a whole rack's play's chance (null: a short rack)
    covered: f64,       // the chance the racks counted exactly hold
    samples: usize,     // how many racks were drawn
    list_ms: f64,       // listing every play's time, which ms cannot cut
    exact: bool,
    walked: f64,
    plays: ThreatPlays<'a>,
    squares: ThreatSquares<'a>, // row by row; null where a tile is
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    out_of_memory: bool,
}

struct ThreatPlays<'a> {
    kept: &'a [ThreatFound],
    held: &'a [ThreatFound],
    order: &'a [u32], // held's plays, best first
    through: Option<usize>,
    cols: usize,
    most: usize,
    keys: &'a Interned,
    holds: ThreatTotal<'a>,
}

impl serde::Serialize for ThreatPlays<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            (self.kept.iter())
                .chain(self.order.iter().map(|&at| &self.held[at as usize]))
                .filter(|play| {
                    self.through.is_none_or(|through| {
                        placed_squares((play.down, play.lane, play.idx, &play.word), self.cols)
                            .any(|at| at == through)
                    })
                })
                .take(self.most)
                .map(|play| ThreatPlay {
                    tiles: self.keys.get(play.id as usize),
                    chance: self.holds.at(play.id as usize),
                    play: kibitzer::JsonPlayRef::Play {
                        down: play.down,
                        lane: play.lane,
                        idx: play.idx,
                        word: &play.word,
                        score: equity::Equity::new(play.score),
                    },
                }),
        )
    }
}

// a board's squares row by row as ThreatSquare writes each, null where a tile
// is, each read from the sums where they are held
struct ThreatSquares<'a> {
    board_tiles: &'a [u8],
    cols: usize,
    square_best: &'a [i32],
    chance: ThreatTotal<'a>,
    expected: ThreatTotal<'a>,
    reach: ThreatTotal<'a>,
}

impl serde::Serialize for ThreatSquares<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(
            (self.board_tiles.chunks(self.cols))
                .zip((0..).step_by(self.cols))
                .map(|(row, from)| ThreatRow {
                    squares: self,
                    row,
                    from,
                }),
        )
    }
}

// a row of ThreatSquares, its first square's place on the board at from
struct ThreatRow<'a> {
    squares: &'a ThreatSquares<'a>,
    row: &'a [u8],
    from: usize,
}

impl serde::Serialize for ThreatRow<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let squares = self.squares;
        serializer.collect_seq((self.row.iter().zip(self.from..)).map(|(&tile, at)| {
            (tile == 0).then(|| ThreatSquare {
                best: equity::Equity::new(squares.square_best[at].max(0))
                    .descaled()
                    .raw(),
                chance: squares.chance.at(at),
                expected: squares.expected.at(at) / equity::SCALE as f64,
                reach: squares.reach.at(at),
            })
        }))
    }
}

// byte strings, each held once, end to end in one buffer and numbered as they
// come, found by their bytes through an open-addressed table of their numbers,
// so that no string is a heap object of its own; cleared, it keeps its room
#[derive(Default)]
struct Interned {
    bytes: Vec<u8>,
    ends: Vec<usize>, // where each string's bytes end
    slots: Vec<u32>,  // a string's number + 1 (0: none), a power of 2 of them
}

impl Interned {
    fn len(&self) -> usize {
        self.ends.len()
    }

    fn get(&self, id: usize) -> &[u8] {
        let start = id.checked_sub(1).map_or(0, |before| self.ends[before]);
        &self.bytes[start..self.ends[id]]
    }

    fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
        self.slots.fill(0);
    }

    // emptied, with no slots, each list's room let go
    fn shrink(&mut self) {
        self.bytes.clear();
        self.bytes.shrink_to_fit();
        self.ends.clear();
        self.ends.shrink_to_fit();
        self.slots.clear();
        self.slots.shrink_to_fit();
    }

    // the slot holding key's number, or the empty one it would take
    fn slot(&self, key: &[u8]) -> usize {
        let mask = self.slots.len() - 1;
        let hash = std::hash::BuildHasher::hash_one(&fash::MyHasherDefault::default(), key);
        let mut at = hash as usize & mask;
        loop {
            match self.slots[at] {
                0 => return at,
                n if self.get(n as usize - 1) == key => return at,
                _ => at = (at + 1) & mask,
            }
        }
    }

    fn find(&self, key: &[u8]) -> Option<u32> {
        if self.slots.is_empty() {
            return None;
        }
        self.slots[self.slot(key)].checked_sub(1)
    }

    // key's number, and whether it is new; none on a refused growth. The
    // table is regrown before it is more than half full.
    fn add(&mut self, key: &[u8]) -> Option<(u32, bool)> {
        if let Some(id) = self.find(key) {
            return Some((id, false));
        }
        if 2 * (self.len() + 1) > self.slots.len() {
            let mut slots = Vec::new();
            let len = (2 * (self.len() + 1)).next_power_of_two();
            slots.try_reserve_exact(len).ok()?;
            slots.resize(len, 0);
            for n in std::mem::replace(&mut self.slots, slots) {
                if n != 0 {
                    let at = self.slot(self.get(n as usize - 1));
                    self.slots[at] = n;
                }
            }
        }
        self.bytes.try_reserve(key.len()).ok()?;
        self.ends.try_reserve(1).ok()?;
        let at = self.slot(key);
        self.bytes.extend_from_slice(key);
        self.ends.push(self.bytes.len());
        self.slots[at] = self.ends.len() as u32;
        Some((self.ends.len() as u32 - 1, true))
    }
}

// a list written as there is room for it; once a growth is refused, each write
// after it is let go, so that the refusal makes no error to report
struct TryWriter {
    list: Vec<u8>,
    refused: bool,
}

impl std::io::Write for TryWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if !self.refused {
            if self.list.try_reserve(buf.len()).is_ok() {
                self.list.extend_from_slice(buf);
            } else {
                self.refused = true;
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// value as json, none where a growth is refused, written in a buffer its rules
// keep from answer to answer, so that only the answer's own string is made, at
// its length
fn try_json_kept(
    rules: &CachedRules,
    value: &impl serde::Serialize,
) -> Result<Option<String>, String> {
    let mut taken = Taken::<Vec<u8>>::from(&rules.answers)?;
    let mut writer = TryWriter {
        list: std::mem::take(&mut *taken),
        refused: false,
    };
    let previous_len = writer.list.len();
    writer.list.clear();
    let written = serde_json::to_writer(&mut writer, value);
    let refused = writer.refused;
    *taken = writer.list;
    // a refused write keeps the room it grew for the smaller answer written in
    // its place.
    if refused {
        return Ok(None);
    }
    let keep = taken.len().max(previous_len);
    if written.is_ok() && taken.capacity() / 2 > keep {
        taken.shrink_to(keep);
    }
    match written {
        Ok(()) => {
            let text = std::str::from_utf8(&taken).map_err(err_to_str)?;
            let mut json = String::new();
            if json.try_reserve_exact(text.len()).is_err() {
                return Ok(None);
            }
            json.push_str(text);
            Ok(Some(json))
        }
        Err(e) => Err(err_to_str(e)),
    }
}

// value as json where a larger answer was refused, written in the room that
// answer grew (which this one fits) and given as the answer itself, so that
// writing it grows nothing; the rules keep no buffer till the next answer
fn json_in_kept_room(rules: &CachedRules, value: &impl serde::Serialize) -> Result<String, String> {
    let mut taken = Taken::<Vec<u8>>::from(&rules.answers)?;
    let mut writer = TryWriter {
        list: std::mem::take(&mut *taken),
        refused: false,
    };
    writer.list.clear();
    match serde_json::to_writer(&mut writer, value) {
        Ok(()) if writer.refused => Err(OUT_OF_MEMORY.into()),
        Ok(()) => String::from_utf8(writer.list).map_err(err_to_str),
        Err(e) => Err(err_to_str(e)),
    }
}

const OUT_OF_MEMORY: &str = "out_of_memory";

// the ways to choose k of n, as a float
fn choose(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |ways, i| ways * (n - i) as f64 / (i + 1) as f64)
}

// each way to deal more tiles from tally (a count each tile) from tile on,
// found with the ways to deal it, while found says go on: held, the tiles
// dealt so far, in tile order, and rest, the tiles in tally from each tile on.
// Path holds the count taken of each tile on the way to a deal; resuming, the
// deal to go on from (found again). True where found said stop, path then
// holding the deal it stopped at
fn deal(
    (tally, rest): (&[u8], &[usize]),
    (tile, more, ways): (usize, usize, f64),
    held: &mut Vec<u8>,
    (path, resuming): (&mut [u8], &mut bool),
    found: &mut dyn FnMut(&[u8], f64) -> bool,
) -> bool {
    if more == 0 {
        *resuming = false;
        return !found(held, ways);
    }
    if rest[tile] < more {
        return false;
    }
    let len = held.len();
    let first = if *resuming { path[tile] as usize } else { 0 };
    held.extend(std::iter::repeat_n(tile as u8, first));
    for take in first..=more.min(tally[tile] as usize) {
        if take > first {
            held.push(tile as u8);
        }
        path[tile] = take as u8;
        let ways = ways * choose(tally[tile] as usize, take);
        let next = (tile + 1, more - take, ways);
        if deal((tally, rest), next, held, (path, resuming), found) {
            return true;
        }
    }
    held.truncate(len);
    false
}

// the racks the opponent may hold while the steps make them (make_racks):
// what the opponent holds; the leave (or the exchange's rack, by its place)
// dealt next, and where its deal stopped (path, resuming); then, made, the
// racks heap sorted, from the place sorting says (the heap built from its
// end, or the racks taken from it, the place being its end); then, sorted,
// the chances summed from the last rack back (the racks yet to sum, the sum,
// its compensation, as Neumaier sums); and how much is made between looks at
// the clock
struct ThreatMaking {
    opponent: OpponentLeaves,
    next: usize,
    path: Vec<u8>,
    resuming: bool,
    sorting: Option<(bool, usize)>,
    summing: Option<(usize, f64, f64)>,
    size: u64,
}

// the next size of work that took size from before to at: a size filling an
// eighth of the time left to deadline, at least 1, at most twice size
fn paced(size: u64, (before, at, deadline): (f64, f64, f64)) -> u64 {
    let fits = (deadline - at).max(0.0) / 8.0 / (at - before).max(f64::MIN_POSITIVE);
    ((size as f64 * fits) as u64).clamp(1, size.saturating_mul(2))
}

// the racks, likeliest first, and of equal chance in their tiles' order: so a
// time cut weighs the most of them
fn rack_order(rack_tiles: &Interned, a: &(u32, f64), b: &(u32, f64)) -> std::cmp::Ordering {
    (b.1.total_cmp(&a.1)).then_with(|| {
        rack_tiles
            .get(a.0 as usize)
            .cmp(rack_tiles.get(b.0 as usize))
    })
}

// the heap over racks[..end] (the last in rack_order at the root) made whole
// below at
fn sift_down(racks: &mut [(u32, f64)], rack_tiles: &Interned, mut at: usize, end: usize) {
    loop {
        let mut child = 2 * at + 1;
        if child >= end {
            break;
        }
        if child + 1 < end && rack_order(rack_tiles, &racks[child], &racks[child + 1]).is_lt() {
            child += 1;
        }
        if !rack_order(rack_tiles, &racks[at], &racks[child]).is_lt() {
            break;
        }
        racks.swap(at, child);
        at = child;
    }
}

// a play's squares it places a tile on, each as row * cols + col
fn placed_squares(
    (down, lane, idx, word): (bool, i8, i8, &[u8]),
    cols: usize,
) -> impl Iterator<Item = usize> + '_ {
    (idx..)
        .zip(word)
        .filter(|&(_, &tile)| tile != 0)
        .map(move |(i, _)| {
            let (row, col) = if down { (i, lane) } else { (lane, i) };
            row as usize * cols + col as usize
        })
}

// a play the opponent may make, its tiles' multiset by its id
struct ThreatFound {
    down: bool,
    lane: i8,
    idx: i8,
    word: Vec<u8>,
    score: i32,
    id: u32,
}

type ThreatRank<'a> = (std::cmp::Reverse<i32>, bool, i8, i8, &'a [u8]);

impl ThreatFound {
    fn rank(&self) -> ThreatRank<'_> {
        (
            std::cmp::Reverse(self.score),
            self.down,
            self.lane,
            self.idx,
            &self.word,
        )
    }
}

impl PartialEq for ThreatFound {
    fn eq(&self, other: &Self) -> bool {
        self.rank() == other.rank()
    }
}

impl Eq for ThreatFound {}

impl PartialOrd for ThreatFound {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ThreatFound {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.rank().cmp(&other.rank())
    }
}

// the top most plays offered, and plays let go, whose words' room the next
// ones offered take over
struct ThreatTop {
    most: usize,
    heap: std::collections::BinaryHeap<ThreatFound>,
    spare: Vec<ThreatFound>,
}

impl ThreatTop {
    fn offer(
        &mut self,
        (down, lane, idx, word): (bool, i8, i8, &[u8]),
        score: i32,
        id: u32,
    ) -> bool {
        if self.heap.len() < self.most {
            if self.heap.try_reserve(1).is_err() {
                return false;
            }
            let mut found = self.spare.pop().unwrap_or_else(|| ThreatFound {
                down,
                lane,
                idx,
                word: Vec::new(),
                score,
                id,
            });
            found.word.clear();
            if found.word.try_reserve(word.len()).is_err() {
                return false;
            }
            found.word.extend_from_slice(word);
            (found.down, found.lane, found.idx) = (down, lane, idx);
            (found.score, found.id) = (score, id);
            self.heap.push(found);
        } else if let Some(mut worst) = self.heap.peek_mut()
            && (std::cmp::Reverse(score), down, lane, idx, word) < worst.rank()
        {
            // the play it replaces gives up its word's room
            let more = word.len().saturating_sub(worst.word.len());
            if worst.word.try_reserve(more).is_err() {
                return false;
            }
            worst.word.clear();
            worst.word.extend_from_slice(word);
            (worst.down, worst.lane, worst.idx) = (down, lane, idx);
            (worst.score, worst.id) = (score, id);
        }
        true
    }

    // the heap's plays' places in it, best first; none on a refused growth
    fn sorted_into(&self, order: &mut Vec<u32>) -> Option<()> {
        order.clear();
        order.try_reserve(self.heap.len()).ok()?;
        order.extend(0..self.heap.len() as u32);
        let found = self.heap.as_slice();
        order.sort_unstable_by(|&a, &b| found[a as usize].cmp(&found[b as usize]));
        Some(())
    }
}

fn threat_key(word: &[u8], key: &mut Vec<u8>) {
    key.clear();
    key.extend(
        (word.iter().filter(|&&tile| tile != 0))
            .map(|&tile| if tile & 0x80 != 0 { 0 } else { tile }),
    );
    key.sort_unstable();
}

// a lane's best score by multiset and place along it
#[derive(Default)]
struct ThreatLane {
    slot: Vec<u32>,
    ids: Vec<u32>,
    best: Vec<i32>,
}

impl ThreatLane {
    // false on a refused growth
    fn reach(&mut self, id: u32, along: usize, stride: usize, score: i32) -> bool {
        let id = id as usize;
        if self.slot.len() <= id {
            if self.slot.try_reserve(id + 1 - self.slot.len()).is_err() {
                return false;
            }
            self.slot.resize(id + 1, u32::MAX);
        }
        if self.slot[id] == u32::MAX {
            if self.ids.try_reserve(1).is_err() || self.best.try_reserve(stride).is_err() {
                return false;
            }
            self.slot[id] = self.ids.len() as u32;
            self.ids.push(id as u32);
            self.best.resize(self.best.len() + stride, i32::MIN);
        }
        let best = &mut self.best[self.slot[id] as usize * stride + along];
        *best = (*best).max(score);
        true
    }

    fn clear(&mut self) {
        self.slot.clear();
        self.ids.clear();
        self.best.clear();
    }

    // as clear makes it, each list's room let go
    fn shrink(&mut self) {
        self.clear();
        self.slot.shrink_to_fit();
        self.ids.shrink_to_fit();
        self.best.shrink_to_fit();
    }

    // the lane's reach, a list of its own that placing lets go as it goes;
    // none on a refused growth
    fn drained(
        &mut self,
        at: impl Fn(usize) -> usize,
        stride: usize,
    ) -> Option<Vec<(u32, u16, i32)>> {
        let reached = self.best.iter().filter(|&&score| score != i32::MIN).count();
        let mut reach = Vec::new();
        reach.try_reserve_exact(reached).ok()?;
        for (&id, row) in self.ids.iter().zip(self.best.chunks(stride)) {
            for (along, &score) in row.iter().enumerate() {
                if score != i32::MIN {
                    reach.push((id, at(along) as u16, score));
                }
            }
            self.slot[id as usize] = u32::MAX;
        }
        self.ids.clear();
        self.best.clear();
        Some(reach)
    }
}

enum ThreatPass<'f> {
    Lanes(
        (u128, u128),
        std::ops::Range<u64>,
        &'f mut movegen::PoolPart,
    ),
    Through(usize),
    Top(
        (u128, u128),
        std::ops::Range<u64>,
        &'f mut movegen::PoolFloor,
    ),
}

// jumbled: the lanes walked twice, every play then the top count
struct ThreatWalk {
    lane: usize,
    from: u64,
    size: u64,
    seen: u64,
    top: ThreatTop,
    floor: movegen::PoolFloor,
    part: movegen::PoolPart,
}

impl ThreatWalk {
    fn new(top: ThreatTop, lane: usize) -> Self {
        Self {
            lane,
            from: 0,
            size: 1,
            seen: 0,
            top,
            floor: Default::default(),
            part: Default::default(),
        }
    }
}

// the sums over racks of what the opponent may hold: each multiset's chance,
// each square's chance, expected best and reach, the best play's expected
// score and the chance of a bingo
#[derive(Default)]
struct ThreatSums {
    holds: Vec<f64>,
    square_chance: Vec<f64>,
    square_expected: Vec<f64>,
    square_reach: Vec<f64>,
    expected_best: f64,
    bingo: f64,
}

fn try_zeros(zeros: &mut Vec<f64>, len: usize) -> Option<()> {
    zeros.clear();
    zeros.try_reserve_exact(len).ok()?;
    zeros.resize(len, 0.0);
    Some(())
}

impl ThreatSums {
    // the sums of nothing, of no multisets or squares, as default makes them
    fn empty(&mut self) {
        self.holds.clear();
        self.square_chance.clear();
        self.square_expected.clear();
        self.square_reach.clear();
        (self.expected_best, self.bingo) = (0.0, 0.0);
    }

    // as empty makes them, the room of the multisets' list let go, the
    // squares' kept
    fn shrink(&mut self) {
        self.empty();
        self.holds.shrink_to_fit();
    }

    // the sums of nothing, of these many multisets and squares, in the room
    // held; none on a refused growth
    fn refill(&mut self, multisets: usize, squares: usize) -> Option<()> {
        (self.expected_best, self.bingo) = (0.0, 0.0);
        try_zeros(&mut self.holds, multisets)?;
        try_zeros(&mut self.square_chance, squares)?;
        try_zeros(&mut self.square_expected, squares)?;
        try_zeros(&mut self.square_reach, squares)
    }
}

// a sum over the racks counted exactly plus each times one over the racks
// drawn, read an entry at a time so that no table of them is made; an entry
// past either's end adds nothing
#[derive(Default)]
struct ThreatTotal<'a> {
    exact: &'a [f64],
    drawn: &'a [f64],
    each: f64,
}

impl ThreatTotal<'_> {
    fn at(&self, i: usize) -> f64 {
        let entry = |sums: &[f64]| sums.get(i).copied().unwrap_or(0.0);
        entry(self.exact) + self.each * entry(self.drawn)
    }
}

// what weighing a rack reads: each multiset's id and best score, each
// multiset's squares with its best score through each, and each square's best
struct ThreatTables<'a> {
    keys: &'a Interned,
    best: &'a [i32],
    reach: &'a [(u16, i32)],
    reach_from: &'a [usize],
    square_best: &'a [i32],
    rack_size: usize,
}

// a rack's weighing, its scratch kept from rack to rack: each square's best
// score through it for the rack stamped
#[derive(Default)]
struct ThreatWeigher {
    rack_square: Vec<(usize, i32)>,
    touched: Vec<usize>,
    distinct: Vec<(u8, u8)>,
    taken: Vec<u8>,
    sub: Vec<u8>,
    stamp: usize,
}

impl ThreatWeigher {
    // emptied, its lists (each a board's squares or a rack's tiles) kept
    fn shrink(&mut self) {
        self.rack_square.clear();
        self.touched.clear();
        self.distinct.clear();
        self.taken.clear();
        self.sub.clear();
        self.stamp = 0;
    }

    // the rack (its tiles in tile order) weighed by weight into sums
    fn weigh(
        &mut self,
        tables: &ThreatTables<'_>,
        rack: &[u8],
        weight: f64,
        sums: &mut ThreatSums,
    ) {
        self.stamp += 1;
        let stamp = self.stamp;
        self.distinct.clear();
        for &tile in rack {
            match self.distinct.last_mut() {
                Some((last, count)) if *last == tile => *count += 1,
                _ => self.distinct.push((tile, 1)),
            }
        }
        self.taken.clear();
        self.taken.resize(self.distinct.len(), 0);
        self.touched.clear();
        let mut top = 0;
        let mut whole = false;
        while let Some(j) = (0..self.distinct.len()).find(|&j| self.taken[j] < self.distinct[j].1) {
            self.taken[..j].fill(0);
            self.taken[j] += 1;
            self.sub.clear();
            for (&(tile, _), &n) in self.distinct.iter().zip(&self.taken) {
                self.sub.extend(std::iter::repeat_n(tile, n as usize));
            }
            let Some(id) = tables.keys.find(&self.sub) else {
                continue;
            };
            let id = id as usize;
            sums.holds[id] += weight;
            top = top.max(tables.best[id]);
            whole |= self.sub.len() == tables.rack_size;
            let reach = &tables.reach[tables.reach_from[id]..tables.reach_from[id + 1]];
            for &(at, score) in reach {
                let at = at as usize;
                let (seen, square) = &mut self.rack_square[at];
                if *seen != stamp {
                    *seen = stamp;
                    *square = score;
                    self.touched.push(at);
                } else {
                    *square = (*square).max(score);
                }
            }
        }
        for &at in &self.touched {
            let score = self.rack_square[at].1;
            sums.square_expected[at] += weight * score as f64;
            sums.square_reach[at] += weight;
            if score == tables.square_best[at] {
                sums.square_chance[at] += weight;
            }
        }
        sums.expected_best += weight * top as f64;
        if whole {
            sums.bingo += weight;
        }
    }
}

// a threats question made, every play listed and every rack dealt, weighed a
// step at a time: the racks counted exactly so far (the likeliest first),
// their sums and what an answer reads
struct Threats {
    keys: Interned, // each multiset's tiles, by its id
    key: Vec<u8>,   // a walk's scratch: a play's multiset
    best: Vec<i32>,
    kept: Vec<ThreatFound>,
    // plays let go, their words' room for the next top's, and an empty list
    // with room for a top's heap
    found: Vec<ThreatFound>,
    found_list: Vec<ThreatFound>,
    order: Vec<u32>, // an answer's top plays, best first
    walk: Option<ThreatWalk>,
    lanes: usize,
    all_listed: bool,
    kept_most: usize,
    lists: movegen::PoolLists,
    count: u64, // how many plays there are
    count_asked: Option<usize>,
    lane: ThreatLane,
    lanes_reach: Vec<Vec<(u32, u16, i32)>>,
    reach: Vec<(u16, i32)>,
    out_of_memory: bool,
    reach_from: Vec<usize>,
    // while reach is built, a lane at a step: the lanes counted or placed, and
    // whether counting is done and placing begun
    reach_lanes: usize,
    reach_placing: bool,
    square_best: Vec<i32>,
    board_tiles: Vec<u8>, // each square's tile, 0 for none
    cols: usize,
    rack_size: usize,
    opponent_rack: usize,
    racks: Vec<(u32, f64)>, // each rack's number in rack_tiles, its chance
    rack_tiles: Interned,
    making: Option<ThreatMaking>, // the racks while they are made
    counted: usize,
    covered: f64,
    exact_sums: ThreatSums,
    weigher: ThreatWeigher,
    rng: rand::rngs::ChaCha20Rng,
    list_ms: f64,
    drawn: (ThreatSums, f64, usize), // the last weighing's draws, each's weight, their number
    spare_sums: ThreatSums,          // room for the next weighing's draws
    onward: Vec<f64>,                // from each rack on, the chances summed
    kwg: std::sync::Arc<CachedKwg>,
    game_config: std::sync::Arc<CachedRules>,
    pool: Vec<u8>,
    available_tally: Vec<u8>, // the tiles unseen, as the question read them
    deal: ThreatDeal,
    move_generator: Lent<std::sync::Arc<CachedRules>>,
}

// a question let go gives its rules its room (ThreatsRoom) and its generator,
// whose walk's buffers are let go alike (shrink_walk_buffers)
impl Drop for Threats {
    fn drop(&mut self) {
        self.move_generator.shrink_walk_buffers();
        if let Some(walk) = self.walk.take() {
            self.retire_top(walk.top);
        }
        let kept = std::mem::take(&mut self.kept);
        self.retire_list(kept);
        let mut room = ThreatsRoom {
            move_generator: self.move_generator.movegen.take(),
            available_tally: std::mem::take(&mut self.available_tally),
            board_tiles: std::mem::take(&mut self.board_tiles),
            deal: std::mem::take(&mut self.deal),
            racks: std::mem::take(&mut self.racks),
            rack_tiles: std::mem::take(&mut self.rack_tiles),
            pool: std::mem::take(&mut self.pool),
            keys: std::mem::take(&mut self.keys),
            key: std::mem::take(&mut self.key),
            best: std::mem::take(&mut self.best),
            found: std::mem::take(&mut self.found),
            found_list: std::mem::take(&mut self.found_list),
            order: std::mem::take(&mut self.order),
            lists: std::mem::take(&mut self.lists),
            lane: std::mem::take(&mut self.lane),
            lanes_reach: std::mem::take(&mut self.lanes_reach),
            reach: std::mem::take(&mut self.reach),
            reach_from: std::mem::take(&mut self.reach_from),
            square_best: std::mem::take(&mut self.square_best),
            exact_sums: std::mem::take(&mut self.exact_sums),
            drawn_sums: std::mem::take(&mut self.drawn.0),
            spare_sums: std::mem::take(&mut self.spare_sums),
            onward: std::mem::take(&mut self.onward),
            weigher: std::mem::take(&mut self.weigher),
        };
        room.shrink();
        keep_threats_room(&self.game_config, room);
    }
}

// a threats question's buffers as it is made: they live with the question,
// reused from step to step, and are given back to its rules as it is let go
// (a one-shot threats as it returns): the lists sized by the board, rack, or
// tiles are kept as they are, and the room of those that grow with what the
// question walks or deals is let go (ThreatsRoom::shrink), so that no rules
// hold a large question's memory for good. One room, with its rules'
// generator, is kept across every rules (threats_room, keep_threats_room): a
// question for other rules takes it, letting the generator go, and grows its
// lists to its own board and rack.
#[derive(Default)]
struct ThreatsRoom {
    move_generator: Option<Movegen>,
    available_tally: Vec<u8>,
    board_tiles: Vec<u8>,
    deal: ThreatDeal,
    racks: Vec<(u32, f64)>,
    rack_tiles: Interned,
    pool: Vec<u8>,
    keys: Interned,
    key: Vec<u8>,
    best: Vec<i32>,
    found: Vec<ThreatFound>,
    found_list: Vec<ThreatFound>,
    order: Vec<u32>,
    lists: movegen::PoolLists,
    lane: ThreatLane,
    lanes_reach: Vec<Vec<(u32, u16, i32)>>,
    reach: Vec<(u16, i32)>,
    reach_from: Vec<usize>,
    square_best: Vec<i32>,
    exact_sums: ThreatSums,
    drawn_sums: ThreatSums,
    spare_sums: ThreatSums,
    onward: Vec<f64>,
    weigher: ThreatWeigher,
}

// dealing the racks' scratch: each tile's count left, the tiles from each tile
// on, the tiles dealt, a rack, and each rack's chance by its number
#[derive(Default)]
struct ThreatDeal {
    left: Vec<u8>,
    rest: Vec<usize>,
    held: Vec<u8>,
    rack: Vec<u8>,
    chances: Vec<f64>,
}

impl ThreatDeal {
    // emptied, the room of the racks' chances let go, the tiles' lists kept
    fn shrink(&mut self) {
        for list in [&mut self.left, &mut self.held, &mut self.rack] {
            list.clear();
        }
        self.rest.clear();
        self.chances.clear();
        self.chances.shrink_to_fit();
    }
}

impl ThreatsRoom {
    // emptied, the lists sized by the board, rack, or tiles kept, the room of
    // the others let go
    fn shrink(&mut self) {
        for list in [
            &mut self.available_tally,
            &mut self.board_tiles,
            &mut self.pool,
            &mut self.key,
        ] {
            list.clear();
        }
        self.deal.shrink();
        self.racks.clear();
        self.racks.shrink_to_fit();
        self.rack_tiles.shrink();
        self.keys.shrink();
        self.best.clear();
        self.best.shrink_to_fit();
        self.square_best.clear();
        self.found.clear();
        self.found.shrink_to_fit();
        self.found_list.clear();
        self.found_list.shrink_to_fit();
        self.order.clear();
        self.order.shrink_to_fit();
        self.lists.shrink();
        self.lane.shrink();
        self.lanes_reach.clear();
        self.lanes_reach.shrink_to_fit();
        self.reach.clear();
        self.reach.shrink_to_fit();
        self.reach_from.clear();
        self.reach_from.shrink_to_fit();
        for sums in [
            &mut self.exact_sums,
            &mut self.drawn_sums,
            &mut self.spare_sums,
        ] {
            sums.shrink();
        }
        self.onward.clear();
        self.onward.shrink_to_fit();
        self.weigher.shrink();
    }
}

// the threats made, by handle; a handle is never used twice
#[derive(Default)]
struct ThreatsMade {
    made: u32,
    live: fash::MyHashMap<u32, Threats>,
}

impl ThreatsMade {
    fn insert(&mut self, threats: Threats) -> Result<u32, String> {
        let handle = self.made.checked_add(1).ok_or("too many threats made")?;
        self.live.try_reserve(1).map_err(|_| OUT_OF_MEMORY)?;
        self.made = handle;
        self.live.insert(handle, threats);
        Ok(handle)
    }
}

static THREATS: std::sync::LazyLock<std::sync::Mutex<ThreatsMade>> =
    std::sync::LazyLock::new(Default::default);

fn no_threats(handle: u32) -> String {
    format!("threats {handle}: none such, or freed")
}

// what threats is asked, every play listed (ms not read)
fn threats_made(req: ThreatsRequest) -> Result<Threats, String> {
    let kwg = (CACHED_KWG
        .read()
        .map_err(err_to_str)?
        .get(&req.lexicon)
        .cloned())
    .ok_or("missing kwg")?;
    let game_config = (CACHED_GAME_CONFIG
        .read()
        .map_err(err_to_str)?
        .get(&req.rules)
        .cloned())
    .ok_or("missing game_config")?;
    threats_with(req, kwg, game_config)
}

// the one threats room kept across every rules, its own rules' if they keep
// it, else another's, whose generator (of those rules) is let go; a new one if
// none is kept
fn threats_room(rules: &CachedRules) -> Result<ThreatsRoom, String> {
    if let Some(room) = rules.threats_rooms.lock().map_err(err_to_str)?.pop() {
        return Ok(room);
    }
    for other in CACHED_GAME_CONFIG.read().map_err(err_to_str)?.values() {
        if let Some(mut room) = other.threats_rooms.lock().map_err(err_to_str)?.pop() {
            room.move_generator = None;
            return Ok(room);
        }
    }
    Ok(ThreatsRoom::default())
}

// a threats room given back to its rules, kept there only when they keep none,
// and any other rules' room let go, so that one room is kept across every
// rules
fn keep_threats_room(rules: &std::sync::Arc<CachedRules>, room: ThreatsRoom) {
    if let Ok(all) = CACHED_GAME_CONFIG.read() {
        for other in all.values() {
            if !std::sync::Arc::ptr_eq(other, rules)
                && let Ok(mut rooms) = other.threats_rooms.lock()
            {
                rooms.clear();
            }
        }
    }
    keep_room(&rules.threats_rooms, room);
}

// threats_made's question, of these tables
fn threats_with(
    req: ThreatsRequest,
    kwg: std::sync::Arc<CachedKwg>,
    game_config: std::sync::Arc<CachedRules>,
) -> Result<Threats, String> {
    if !kwg.fits_alphabet(game_config.alphabet().len()) {
        return Err(format!(
            "lexicon: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }
    let rack_size = game_config.rack_size() as usize;
    if req.rack.len() > rack_size {
        return Err(format!(
            "rack: max {rack_size} tiles, found {} tiles",
            req.rack.len()
        ));
    }
    let mut room = threats_room(&game_config)?;
    let mut kibitzer = kibitzer::Kibitzer {
        available_tally: std::mem::take(&mut room.available_tally),
        board_tiles: std::mem::take(&mut room.board_tiles),
    };
    let made = threats_in_room(req, kwg, game_config.clone(), &mut kibitzer, &mut room);
    if made.is_err() {
        // a question refused gives back the room it took, cut as one let go
        (room.available_tally, room.board_tiles) = (kibitzer.available_tally, kibitzer.board_tiles);
        room.shrink();
        keep_threats_room(&game_config, room);
    }
    made
}

// threats_made's question, made in the room it took, whose buffers it only
// borrows till every check has passed
fn threats_in_room(
    req: ThreatsRequest,
    kwg: std::sync::Arc<CachedKwg>,
    game_config: std::sync::Arc<CachedRules>,
    kibitzer: &mut kibitzer::Kibitzer,
    room: &mut ThreatsRoom,
) -> Result<Threats, String> {
    let rack_size = game_config.rack_size() as usize;
    let alphabet_len = game_config.alphabet().len() as usize;
    let dim = game_config.board_layout().dim();
    let cols = dim.cols as usize;
    let squares = dim.rows as usize * cols;
    kibitzer.available_tally.clear();
    kibitzer.board_tiles.clear();
    if kibitzer
        .available_tally
        .try_reserve_exact(alphabet_len)
        .is_err()
        || kibitzer.board_tiles.try_reserve_exact(squares).is_err()
    {
        return Err(OUT_OF_MEMORY.into());
    }
    kibitzer
        .prepare(&game_config, &req.rack, &req.board_tiles)
        .map_err(wolges_err)?;
    if let Some(unseen) = req.unseen {
        if !req.rack.is_empty() {
            return Err("rack, unseen: give one or the other".into());
        }
        if unseen.len() != alphabet_len {
            return Err(format!(
                "unseen: a count each of {alphabet_len} tiles, found {} counts",
                unseen.len()
            ));
        }
        kibitzer.available_tally = unseen;
    }
    let unseen = &kibitzer.available_tally;
    let num_unseen = unseen.iter().map(|&count| count as usize).sum::<usize>();
    let opponent_rack = rack_size.min(num_unseen);
    let opponent = opponent_leaves((req.known, req.kept, req.inferred), opponent_rack, unseen)?;
    // the racks the opponent may hold are made by the steps (make_racks)
    room.rack_tiles.clear();
    room.racks.clear();
    let ThreatDeal {
        left,
        rest,
        held,
        rack,
        chances,
    } = &mut room.deal;
    chances.clear();
    left.clear();
    rest.clear();
    held.clear();
    rack.clear();
    if left.try_reserve_exact(alphabet_len).is_err()
        || rest.try_reserve_exact(alphabet_len + 1).is_err()
        || held.try_reserve_exact(opponent_rack).is_err()
        || rack.try_reserve_exact(opponent_rack).is_err()
    {
        return Err(OUT_OF_MEMORY.into());
    }
    left.resize(alphabet_len, 0);
    rest.resize(alphabet_len + 1, 0);
    let mut path = Vec::new();
    if path.try_reserve_exact(alphabet_len).is_err() {
        return Err(OUT_OF_MEMORY.into());
    }
    path.resize(alphabet_len, 0);

    room.pool.clear();
    room.weigher.rack_square.clear();
    room.square_best.clear();
    if room.pool.try_reserve_exact(num_unseen).is_err()
        || room.weigher.rack_square.try_reserve_exact(squares).is_err()
        || room.square_best.try_reserve_exact(squares).is_err()
    {
        return Err(OUT_OF_MEMORY.into());
    }
    room.pool.extend(
        (0u8..)
            .zip(unseen.iter())
            .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize)),
    );
    room.weigher.rack_square.resize(squares, (usize::MAX, 0));
    room.weigher.stamp = 0;
    room.square_best.resize(squares, i32::MIN);
    let move_generator = Lent {
        rules: game_config.clone(),
        movegen: Some(match room.move_generator.take() {
            Some(mut movegen) => {
                movegen.reset_for_another_kwg();
                movegen
            }
            None => game_config.own_generator()?,
        }),
    };
    let seed = req
        .seed
        .unwrap_or_else(|| RNG.with(|rng| rng.borrow_mut().next_u64()));
    // every check passed: the room's buffers are the question's, the others
    // emptied as a new question's are made
    let room = std::mem::take(room);
    let (mut exact_sums, mut drawn_sums) = (room.exact_sums, room.drawn_sums);
    exact_sums.empty();
    drawn_sums.empty();
    let (mut keys, mut lists, mut lane) = (room.keys, room.lists, room.lane);
    keys.clear();
    lists.clear();
    lane.clear();
    let mut reach_from = room.reach_from;
    reach_from.clear();
    let (mut lanes_reach, mut reach, mut best) = (room.lanes_reach, room.reach, room.best);
    lanes_reach.clear();
    reach.clear();
    best.clear();
    Ok(Threats {
        exact_sums,
        weigher: room.weigher,
        keys,
        key: room.key,
        best,
        kept: Vec::new(),
        found: room.found,
        found_list: room.found_list,
        order: room.order,
        walk: None,
        lanes: dim.rows as usize + cols,
        all_listed: false,
        kept_most: 0,
        lists,
        count: 0,
        count_asked: req.count,
        lane,
        lanes_reach,
        reach,
        out_of_memory: false,
        reach_from,
        reach_lanes: 0,
        reach_placing: false,
        square_best: room.square_best,
        board_tiles: std::mem::take(&mut kibitzer.board_tiles),
        cols,
        rack_size,
        opponent_rack,
        racks: room.racks,
        rack_tiles: room.rack_tiles,
        making: Some(ThreatMaking {
            opponent,
            next: 0,
            path,
            resuming: false,
            sorting: None,
            summing: None,
            size: 1,
        }),
        counted: 0,
        covered: 0.0,
        rng: rand::rngs::ChaCha20Rng::seed_from_u64(seed),
        list_ms: 0.0,
        drawn: (drawn_sums, 0.0, 0),
        spare_sums: room.spare_sums,
        onward: room.onward,
        kwg,
        game_config,
        pool: room.pool,
        available_tally: std::mem::take(&mut kibitzer.available_tally),
        deal: room.deal,
        move_generator,
    })
}

impl Threats {
    // a top of most plays, taking over the room of plays let go
    fn top(&mut self, most: usize) -> ThreatTop {
        ThreatTop {
            most,
            heap: std::mem::take(&mut self.found_list).into(),
            spare: std::mem::take(&mut self.found),
        }
    }

    // a top let go, its plays' room kept for the next top
    fn retire_top(&mut self, top: ThreatTop) {
        self.retire_list(top.heap.into_vec());
        self.retire_list(top.spare);
    }

    // plays let go, their room kept in found (let go with them where found's
    // growth is refused), and the larger empty list kept for a top's heap
    fn retire_list(&mut self, mut list: Vec<ThreatFound>) {
        if list.capacity() > self.found.capacity() {
            std::mem::swap(&mut list, &mut self.found);
        }
        if self.found.try_reserve(list.len()).is_ok() {
            self.found.append(&mut list);
        }
        list.clear();
        if list.capacity() > self.found_list.capacity() {
            self.found_list = list;
        }
    }

    // a walk from lane on, its top of most plays
    fn new_walk(&mut self, most: usize, lane: usize) {
        let walk = ThreatWalk::new(self.top(most), lane);
        if let Some(old) = self.walk.replace(walk) {
            self.retire_top(old.top);
        }
    }

    fn jumbled(&self) -> bool {
        matches!(
            self.game_config.game_rules(),
            game_config::GameRules::Jumbled
        )
    }

    fn walk_passes(&self) -> usize {
        if self.jumbled() {
            2 * self.lanes
        } else {
            self.lanes
        }
    }

    fn snapshot_walk(
        &mut self,
        pass: ThreatPass,
        top: &mut ThreatTop,
    ) -> Result<Option<u64>, String> {
        if self.pool.is_empty() {
            return Ok(Some(0));
        }
        let vocab_view = movegen::Vocab::bare(&self.kwg.kwg);
        let board_snapshot = movegen::BoardSnapshot::new(
            &self.board_tiles,
            &self.game_config,
            &vocab_view,
            &self.game_config.no_leaves,
        );
        let cols = self.cols;
        let jumbled = matches!(
            self.game_config.game_rules(),
            game_config::GameRules::Jumbled
        );
        let aggregate = !self.all_listed && matches!(pass, ThreatPass::Lanes(..));
        let offer = !(jumbled && aggregate);
        let keys = &mut self.keys;
        let best = &mut self.best;
        let lane_reach = &mut self.lane;
        let stride = self.cols.max(self.lanes - self.cols);
        let square_best = &mut self.square_best;
        let count = &mut self.count;
        let most = top.most;
        let key = &mut self.key;
        let mut held = true;
        let found = |down: bool, lane: i8, idx: i8, word: &[u8], score: i32| {
            if !held {
                return;
            }
            threat_key(word, key);
            if best.try_reserve(1).is_err() {
                held = false;
                return;
            }
            let id = match keys.add(key) {
                Some((id, false)) => {
                    if aggregate {
                        best[id as usize] = best[id as usize].max(score);
                    }
                    id
                }
                Some((id, true)) => {
                    best.push(if aggregate { score } else { i32::MIN });
                    id
                }
                None => {
                    held = false;
                    return;
                }
            };
            if aggregate {
                *count += 1;
                for at in placed_squares((down, lane, idx, word), cols) {
                    square_best[at] = square_best[at].max(score);
                    let along = if down { at / cols } else { at % cols };
                    if !lane_reach.reach(id, along, stride, score) {
                        held = false;
                        return;
                    }
                }
            }
            if offer {
                held = top.offer((down, lane, idx, word), score, id);
            }
        };
        let seen = match pass {
            ThreatPass::Through(at) => {
                self.move_generator.pool_plays_spans_through_top(
                    &board_snapshot,
                    &self.pool,
                    ((at / cols) as i8, (at % cols) as i8),
                    most,
                    found,
                );
                0
            }
            // a window of n multisets walks at most n blank choices
            // (a classic game's walk, at most n nodes, in every pass)
            ThreatPass::Lanes(lanes, window, part) if aggregate || !jumbled => {
                let budget = window.end - window.start;
                self.move_generator.pool_plays_best_part(
                    &board_snapshot,
                    &self.pool,
                    movegen::PoolWindow { lanes, window },
                    budget,
                    (&mut self.lists, part),
                    found,
                )
            }
            ThreatPass::Lanes(lanes, window, _) => self.move_generator.pool_plays_window(
                &board_snapshot,
                &self.pool,
                lanes,
                window,
                None,
                found,
            ),
            ThreatPass::Top(lanes, window, floor) => self.move_generator.pool_plays_top_window(
                &board_snapshot,
                &self.pool,
                movegen::PoolWindow { lanes, window },
                most,
                (&mut self.lists, floor),
                found,
            ),
        };
        Ok((held && !self.move_generator.out_of_memory()).then_some(seen))
    }

    fn walk_lanes(
        &mut self,
        deadline: Option<f64>,
        now: &impl Fn() -> f64,
    ) -> Result<Option<f64>, String> {
        if self.walk.is_none() || self.out_of_memory {
            return Ok(None);
        }
        let rows = self.lanes - self.cols;
        let passes = self.walk_passes();
        let from = now();
        let mut at = from;
        let mut walked = false;
        while let Some(mut walk) = self.walk.take() {
            if walked && deadline.is_some_and(|deadline| at >= deadline) {
                self.walk = Some(walk);
                break;
            }
            if walk.lane == passes {
                if !self.all_listed {
                    // every lane walked: the pool lists kept from lane to lane
                    // are let go before the reach is built
                    self.lists.shrink();
                    let keys = self.keys.len();
                    if !self.reach_placing {
                        if self.reach_from.is_empty() {
                            if self.reach_from.try_reserve_exact(keys + 1).is_err() {
                                self.out_of_memory = true;
                                self.walk = Some(walk);
                                break;
                            }
                            self.reach_from.resize(keys + 1, 0usize);
                        }
                        if let Some(lane) = self.lanes_reach.get(self.reach_lanes) {
                            for &(id, _, _) in lane {
                                self.reach_from[id as usize + 1] += 1;
                            }
                            self.reach_lanes += 1;
                        } else {
                            for id in 0..keys {
                                self.reach_from[id + 1] += self.reach_from[id];
                            }
                            self.reach.clear();
                            if self.reach.try_reserve_exact(self.reach_from[keys]).is_err() {
                                self.out_of_memory = true;
                                self.walk = Some(walk);
                                break;
                            }
                            self.reach.resize(self.reach_from[keys], (0u16, 0i32));
                            self.reach_placing = true;
                            self.reach_lanes = 0;
                        }
                    } else if let Some(lane) = self.lanes_reach.get_mut(self.reach_lanes) {
                        // each id's start is its next place while placing,
                        // so that it ends where the next id starts
                        for (id, along, score) in std::mem::take(lane) {
                            self.reach[self.reach_from[id as usize]] = (along, score);
                            self.reach_from[id as usize] += 1;
                        }
                        self.reach_lanes += 1;
                    } else {
                        let squares = self.square_best.len();
                        if self.exact_sums.refill(keys, squares).is_none() {
                            self.exact_sums.empty();
                            self.out_of_memory = true;
                            self.walk = Some(walk);
                            break;
                        }
                        // placed, each id's start is where the one before it
                        // ended, and the lanes' reach is let go
                        self.reach_from.copy_within(0..keys, 1);
                        self.reach_from[0] = 0;
                        self.lanes_reach.clear();
                        self.lanes_reach.shrink_to_fit();
                        self.all_listed = true;
                    }
                    if !self.all_listed {
                        walked = true;
                        if deadline.is_some() {
                            at = now();
                        }
                        self.walk = Some(walk);
                        continue;
                    }
                }
                self.kept_most = walk.top.most;
                let kept = std::mem::replace(&mut self.kept, walk.top.heap.into_sorted_vec());
                self.retire_list(kept);
                self.retire_list(walk.top.spare);
                break;
            }
            let lane = walk.lane % self.lanes;
            let lanes = if lane < rows {
                (1 << lane, 0)
            } else {
                (0, 1 << (lane - rows))
            };
            let size = if deadline.is_some() {
                walk.size
            } else {
                u64::MAX
            };
            let to = walk.from.saturating_add(size);
            let before = at;
            let pass = if walk.lane < self.lanes {
                ThreatPass::Lanes(lanes, walk.from..to, &mut walk.part)
            } else {
                ThreatPass::Top(lanes, walk.from..to, &mut walk.floor)
            };
            match self.snapshot_walk(pass, &mut walk.top)? {
                Some(seen) => walk.seen = seen,
                None => {
                    self.out_of_memory = true;
                    self.walk = Some(walk);
                    break;
                }
            }
            walked = true;
            if let Some(deadline) = deadline {
                at = now();
                walk.size = paced(walk.size, (before, at, deadline));
            }
            let stopped = walk.part.stopped_at();
            if walk.seen <= to && stopped.is_none() {
                if !self.all_listed && walk.lane < self.lanes {
                    let cols = self.cols;
                    let at = |along: usize| {
                        if lane < rows {
                            lane * cols + along
                        } else {
                            along * cols + (lane - rows)
                        }
                    };
                    let stride = cols.max(rows);
                    match self.lane.drained(at, stride) {
                        Some(reached) if self.lanes_reach.try_reserve(1).is_ok() => {
                            self.lanes_reach.push(reached);
                        }
                        _ => {
                            self.out_of_memory = true;
                            self.walk = Some(walk);
                            break;
                        }
                    }
                }
                walk.lane += 1;
                walk.from = 0;
                walk.seen = 0;
                walk.size = 1;
                // a lane's lists cleared, their room kept for the next: held
                // end to end, that room is the largest one lane's lists
                self.lists.clear();
            } else {
                walk.from = stopped.unwrap_or(to);
            }
            self.walk = Some(walk);
        }
        let to = if deadline.is_some() { at } else { now() };
        self.list_ms += to - from;
        Ok(Some(to))
    }

    // the racks the opponent may hold made (ThreatMaking), till deadline if
    // given: whether they all are. Each rack's chance is a leave's chance and
    // the rest of the rack dealt from the tiles unseen but the leave's (after
    // an exchange, each rack whole, its chance its weight's share)
    fn make_racks(
        &mut self,
        deadline: Option<f64>,
        now: &impl Fn() -> f64,
    ) -> Result<bool, String> {
        let Some(mut making) = self.making.take() else {
            return Ok(true);
        };
        let opponent_rack = self.opponent_rack;
        let unseen = &self.available_tally;
        let rack_tiles = &mut self.rack_tiles;
        let racks = &mut self.racks;
        let onward = &mut self.onward;
        let ThreatDeal {
            left,
            rest,
            held,
            rack,
            chances,
        } = &mut self.deal;
        // each leave the opponent may keep, with its weight, read where it is
        // held; none (no kept leaves, or an inference holding none) deals the
        // whole rack
        let opponent = &making.opponent;
        let kept = match opponent {
            OpponentLeaves::Listed(listed) => listed.len(),
            OpponentLeaves::Inferred(inferred) => inferred.leaves.len(),
        };
        let leaves = kept.max(1);
        let leave = |i: usize| match opponent {
            _ if kept == 0 => (&[][..], 1.0),
            OpponentLeaves::Listed(listed) => (&listed[i].0[..], listed[i].1),
            OpponentLeaves::Inferred(inferred) => {
                (inferred.leaves.leave(i), inferred.leaves.weight(i))
            }
        };
        // after an exchange, the racks its mover may hold now, each whole
        let exchange_racks = match opponent {
            OpponentLeaves::Inferred(inferred) => inferred.racks.as_deref(),
            OpponentLeaves::Listed(_) => None,
        };
        let total = (0..leaves).map(|i| leave(i).1).sum::<f64>();
        let mut at = deadline.map(|_| now());
        loop {
            let before = at;
            let mut budget = if deadline.is_some() {
                making.size
            } else {
                u64::MAX
            };
            let mut refused = false;
            let mut add = |tiles: &[u8], chance: f64| {
                if budget == 0 {
                    return false;
                }
                budget -= 1;
                if chances.try_reserve(1).is_err() {
                    refused = true;
                    return false;
                }
                match rack_tiles.add(tiles) {
                    Some((id, false)) => chances[id as usize] += chance,
                    Some((_, true)) => chances.push(chance),
                    None => refused = true,
                }
                !refused
            };
            let done = match making.sorting {
                None => match exchange_racks {
                    Some(racks) => {
                        let total = racks.total();
                        // each rack's counts, a count a letter of its own
                        left.resize(racks.num_letters(), 0);
                        let stopped =
                            racks.each_rack_from(making.next, left, |_, counts, weight| {
                                rack.clear();
                                rack.extend((0u8..).zip(counts.iter()).flat_map(
                                    |(tile, &count)| std::iter::repeat_n(tile, count as usize),
                                ));
                                add(rack, weight / total)
                            });
                        making.next = stopped.unwrap_or(0);
                        stopped.is_none()
                    }
                    None => {
                        let mut stopped = false;
                        while !stopped && making.next < leaves {
                            let (leave, weight) = leave(making.next);
                            if weight == 0.0 {
                                making.next += 1;
                                continue;
                            }
                            left.copy_from_slice(unseen);
                            for &tile in leave {
                                left[tile as usize] -= 1;
                            }
                            for tile in (0..left.len()).rev() {
                                rest[tile] = rest[tile + 1] + left[tile] as usize;
                            }
                            let more = opponent_rack - leave.len();
                            let chance = weight / total / choose(rest[0], more);
                            held.clear();
                            stopped = deal(
                                (left, rest),
                                (0, more, chance),
                                held,
                                (&mut making.path, &mut making.resuming),
                                &mut |dealt, ways| {
                                    rack.clear();
                                    rack.extend_from_slice(leave);
                                    rack.extend_from_slice(dealt);
                                    rack.sort_unstable();
                                    add(rack, ways)
                                },
                            );
                            making.resuming = stopped;
                            if !stopped {
                                making.next += 1;
                            }
                        }
                        !stopped
                    }
                },
                Some(_) => false,
            };
            if refused {
                self.making = Some(making);
                return Err(OUT_OF_MEMORY.into());
            }
            if done {
                // every rack made: the heap built from its last parent on, a
                // sift paced afresh
                racks.clear();
                if racks.try_reserve_exact(chances.len()).is_err() {
                    self.making = Some(making);
                    return Err(OUT_OF_MEMORY.into());
                }
                racks.extend((0..).zip(chances.iter().copied()));
                making.sorting = Some((true, racks.len() / 2));
                making.size = 1;
            } else if let Some((mut left, mut sum, mut compensation)) = making.summing {
                let mut adds = budget;
                while left > 0 && adds > 0 {
                    left -= 1;
                    let chance = racks[left].1;
                    let next = sum + chance;
                    compensation += (sum.max(chance) - next) + sum.min(chance);
                    sum = next;
                    onward[left] = sum + compensation;
                    adds -= 1;
                }
                if left == 0 {
                    return Ok(true);
                }
                making.summing = Some((left, sum, compensation));
            } else if let Some((building, mut place)) = making.sorting {
                let len = racks.len();
                let mut sifts = budget;
                if building {
                    while place > 0 && sifts > 0 {
                        place -= 1;
                        sift_down(racks, rack_tiles, place, len);
                        sifts -= 1;
                    }
                    if place > 0 {
                        making.sorting = Some((true, place));
                    } else {
                        making.sorting = Some((false, len));
                        place = len;
                    }
                }
                if let Some((false, _)) = making.sorting {
                    while place > 1 && sifts > 0 {
                        place -= 1;
                        racks.swap(0, place);
                        sift_down(racks, rack_tiles, 0, place);
                        sifts -= 1;
                    }
                    if place <= 1 {
                        // sorted: the sums made from the last rack back
                        onward.clear();
                        if onward.try_reserve_exact(len).is_err() {
                            self.making = Some(making);
                            return Err(OUT_OF_MEMORY.into());
                        }
                        onward.resize(len, 0.0);
                        making.summing = Some((len, 0.0, 0.0));
                    } else {
                        making.sorting = Some((false, place));
                    }
                }
            }
            let (Some(deadline), Some(before)) = (deadline, before) else {
                continue;
            };
            let now_at = now();
            at = Some(now_at);
            making.size = paced(making.size, (before, now_at, deadline));
            if now_at >= deadline {
                self.making = Some(making);
                return Ok(false);
            }
        }
    }

    // the racks not yet counted counted exactly, the likeliest first, till
    // half (if given) passes, then racks drawn from those left (each as likely
    // as its chance) till deadline does; the answer, as ThreatsAnswer. Each
    // rack weighs its chance in (ThreatWeigher::weigh), each draw the chance
    // left over the draws. A step that does not weigh answers from the last
    // one's draws. The plays: those placing a tile on square if given, count
    // of them (else as many as asked of the handle).
    fn step(
        &mut self,
        half: Option<f64>,
        deadline: Option<f64>,
        weigh: bool,
        (count, square): (Option<usize>, Option<[usize; 2]>),
        now: &impl Fn() -> f64,
    ) -> Result<String, String> {
        let rows = self.board_tiles.len() / self.cols;
        let through = match square {
            None => None,
            Some([row, col]) if row < rows && col < self.cols => Some(row * self.cols + col),
            Some([row, col]) => return Err(format!("square: [{row}, {col}] is off the board")),
        };
        let most = count.or(self.count_asked).unwrap_or(usize::MAX);
        let whole = self.all_listed && !self.jumbled() && self.kept.len() as u64 == self.count;
        let walks_most =
            |walk: &Option<ThreatWalk>| walk.as_ref().is_some_and(|walk| walk.top.most >= most);
        if !self.all_listed && self.walk.is_none() {
            self.new_walk(most, 0);
        }
        if self.all_listed && self.jumbled() && self.kept_most < most && !walks_most(&self.walk) {
            self.new_walk(most, self.lanes);
        }
        if self.all_listed
            && !self.jumbled()
            && !whole
            && self.kept.len() < most
            && !self.out_of_memory
            && !walks_most(&self.walk)
        {
            self.new_walk(most, 0);
        }
        // the racks made first, within the time
        let weigh = weigh && self.make_racks(deadline, now)?;
        let walked_to = if weigh {
            self.walk_lanes(deadline, now)?
        } else {
            None
        };
        let weigh =
            weigh && walked_to.is_none_or(|to| deadline.is_none_or(|deadline| to < deadline));
        let whole = self.all_listed && !self.jumbled() && self.kept.len() as u64 == self.count;
        let mut refused = false;
        if self.all_listed {
            let tables = ThreatTables {
                keys: &self.keys,
                best: &self.best,
                reach: &self.reach,
                reach_from: &self.reach_from,
                square_best: &self.square_best,
                rack_size: self.rack_size,
            };
            let from = self.counted;
            while weigh && self.counted < self.racks.len() {
                if self.counted > from && half.is_some_and(|half| now() >= half) {
                    break;
                }
                let (rack, chance) = self.racks[self.counted];
                let rack = self.rack_tiles.get(rack as usize);
                self.weigher
                    .weigh(&tables, rack, chance, &mut self.exact_sums);
                self.covered += chance;
                self.counted += 1;
            }
            let exact = self.counted == self.racks.len();
            let mut drawn_sums = std::mem::take(&mut self.spare_sums);
            drawn_sums.empty();
            let mut samples = 0usize;
            let mut rest_chance = 0.0;
            if weigh && !exact {
                if drawn_sums
                    .refill(self.keys.len(), self.square_best.len())
                    .is_some()
                {
                    rest_chance = self.onward[self.counted];
                } else {
                    drawn_sums.empty();
                    refused = true;
                }
                let onward = &self.onward[self.counted..];
                while rest_chance > 0.0
                    && !(samples > 0 && deadline.is_some_and(|deadline| now() >= deadline))
                {
                    // the rack the draw falls in, counted from the first,
                    // found as the last whose sum from it on reaches what
                    // is left past the draw
                    let past = rest_chance - self.rng.random::<f64>() * rest_chance;
                    let i = (onward.partition_point(|&sum| sum >= past)).max(1) - 1;
                    let rack = self.rack_tiles.get(self.racks[self.counted + i].0 as usize);
                    self.weigher.weigh(&tables, rack, 1.0, &mut drawn_sums);
                    samples += 1;
                }
            }
            let each = if samples > 0 {
                rest_chance / samples as f64
            } else {
                0.0
            };
            if weigh {
                std::mem::swap(&mut self.drawn.0, &mut drawn_sums);
                (self.drawn.1, self.drawn.2) = (each, samples);
            }
            self.spare_sums = drawn_sums;
        }
        let exact = self.all_listed && self.counted == self.racks.len();
        let passes = self.walk_passes() as f64;
        let walked = match &self.walk {
            // every lane walked, reach not yet built
            Some(walk) if walk.lane == self.walk_passes() => 1.0 - 1e-9,
            Some(walk) if walk.seen > 0 => {
                (walk.lane as f64 + walk.from as f64 / walk.seen as f64) / passes
            }
            Some(walk) => walk.lane as f64 / passes,
            None if !self.all_listed => 0.0,
            None => 1.0,
        };
        let samples = if exact { 0 } else { self.drawn.2 };
        let mut out_of_memory = self.out_of_memory || refused;
        let mut page = self.top(most);
        if let Some(at) = through
            && !whole
            && self
                .snapshot_walk(ThreatPass::Through(at), &mut page)?
                .is_none()
        {
            out_of_memory = true;
        }
        let top = match through {
            Some(_) if !whole => Some(&page),
            _ if !self.all_listed => self.walk.as_ref().map(|walk| &walk.top),
            _ => None,
        };
        let mut order = std::mem::take(&mut self.order);
        order.clear();
        if top.is_some_and(|top| top.sorted_into(&mut order).is_none()) {
            order.clear();
            out_of_memory = true;
        }
        let held = top.map_or(&[][..], |top| top.heap.as_slice());
        let kept = if top.is_none() { &self.kept[..] } else { &[] };
        let (drawn_sums, each, _) = &self.drawn;
        let total = |pick: fn(&ThreatSums) -> &[f64]| ThreatTotal {
            exact: pick(&self.exact_sums),
            drawn: pick(drawn_sums),
            each: *each,
        };
        let squares = ThreatSquares {
            board_tiles: &self.board_tiles,
            cols: self.cols,
            square_best: &self.square_best,
            chance: total(|sums| &sums.square_chance),
            expected: total(|sums| &sums.square_expected),
            reach: total(|sums| &sums.square_reach),
        };
        let mut answer = ThreatsAnswer {
            racks: self.racks.len(),
            count: self.count,
            expected_best: (self.exact_sums.expected_best + each * drawn_sums.expected_best)
                / equity::SCALE as f64,
            bingo: (self.opponent_rack == self.rack_size)
                .then_some(self.exact_sums.bingo + each * drawn_sums.bingo),
            covered: if exact { 1.0 } else { self.covered },
            samples,
            list_ms: self.list_ms,
            exact: exact && self.walk.is_none(),
            walked,
            plays: ThreatPlays {
                kept,
                held,
                order: &order,
                through,
                cols: self.cols,
                most,
                keys: &self.keys,
                holds: total(|sums| &sums.holds),
            },
            squares,
            out_of_memory,
        };
        let json = match try_json_kept(&self.game_config, &answer)? {
            Some(json) => json,
            None => {
                answer.plays.kept = &[];
                answer.plays.order = &[];
                answer.out_of_memory = true;
                json_in_kept_room(&self.game_config, &answer)?
            }
        };
        self.order = order;
        self.retire_top(page);
        Ok(json)
    }
}

// a time to run, as a request's ms gives it: a deadline from now
fn threats_deadline(ms: Option<f64>, now: &impl Fn() -> f64) -> Result<Option<f64>, String> {
    match ms {
        Some(ms) if ms >= 0.0 && ms.is_finite() => Ok(Some(now() + ms)),
        Some(ms) => Err(format!("ms: {ms} is not a time to run")),
        None => Ok(None),
    }
}

// threats in one call: listing every play counts against ms, the racks counted
// exactly in half of what is left and drawn in the rest
#[wasm_bindgen]
pub fn threats(req_str: String) -> Result<String, JsValue> {
    Ok(do_threats(&req_str, step_clock)?)
}

fn do_threats(req_str: &str, now: impl Fn() -> f64) -> Result<String, String> {
    let req = serde_json::from_str::<ThreatsRequest>(req_str).map_err(err_to_str)?;
    let deadline = threats_deadline(req.ms, &now)?;
    let square = req.square;
    let mut threats = threats_made(req)?;
    threats.make_racks(None, &now)?;
    threats.new_walk(threats.count_asked.unwrap_or(usize::MAX), 0);
    let listed = threats.walk_lanes(None, &now)?.unwrap_or_else(&now);
    let half = deadline.map(|deadline| listed + (deadline - listed).max(0.0) / 2.0);
    threats.step(half, deadline, true, (None, square), &now)
}

// threats_new: a threats question as threats takes it (ms not read), every
// play listed now, its racks left to threats_step; its handle
#[wasm_bindgen]
pub fn threats_new(req_str: String) -> Result<u32, JsValue> {
    Ok(do_threats_new(&req_str)?)
}

fn do_threats_new(req_str: &str) -> Result<u32, String> {
    let req = serde_json::from_str::<ThreatsRequest>(req_str).map_err(err_to_str)?;
    let threats = threats_made(req)?;
    THREATS.lock().map_err(err_to_str)?.insert(threats)
}

// threats_step: ms, a time to run (none: every rack counted; 0: nothing more
// weighed, the answer from what was). The racks not yet counted counted
// exactly in the first half of it, then racks drawn from those left in the
// rest; the answer as threats gives it, exact once every rack is counted, its
// plays those through square ([row, col]) if given, count of them if given
// (else as many as threats_new was asked for)
#[derive(serde::Deserialize)]
struct ThreatsStepRequest {
    #[serde(deserialize_with = "nullable")]
    ms: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    count: Option<usize>,
    #[serde(deserialize_with = "nullable")]
    square: Option<[usize; 2]>,
}

#[wasm_bindgen]
pub fn threats_step(threats: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_threats_step(threats, &req_str, step_clock)?)
}

fn do_threats_step(handle: u32, req_str: &str, now: impl Fn() -> f64) -> Result<String, String> {
    let req = serde_json::from_str::<ThreatsStepRequest>(req_str).map_err(err_to_str)?;
    let deadline = threats_deadline(req.ms, &now)?;
    let half = (req.ms.zip(deadline)).map(|(ms, deadline)| deadline - ms / 2.0);
    let weigh = req.ms != Some(0.0);
    let mut made = THREATS.lock().map_err(err_to_str)?;
    let threats = (made.live.get_mut(&handle)).ok_or_else(|| no_threats(handle))?;
    threats.step(half, deadline, weigh, (req.count, req.square), &now)
}

// a threats question let go, with the plays and racks it holds
#[wasm_bindgen]
pub fn threats_free(threats: u32) -> Result<(), JsValue> {
    Ok(do_threats_free(threats)?)
}

fn do_threats_free(handle: u32) -> Result<(), String> {
    let mut made = THREATS.lock().map_err(err_to_str)?;
    made.live
        .remove(&handle)
        .map(|_| ())
        .ok_or_else(|| no_threats(handle))
}

#[wasm_bindgen]
extern "C" {
    // performance.now, whose throw (where there is no performance object)
    // comes back as an error, never unwinding the wasm
    #[wasm_bindgen(catch, js_namespace = performance, js_name = now)]
    fn performance_now() -> Result<f64, JsValue>;
}

// the clock a step's time is read on: performance.now, which only moves
// forward, and Date.now only where there is no performance.now
fn step_clock() -> f64 {
    performance_now().unwrap_or_else(|_| js_sys::Date::now())
}

// a step of a sim, as SimReport
#[wasm_bindgen]
pub fn sim_step(sim: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_sim_step(sim, &req_str, step_clock, page_clock)?)
}

// a step read on now, its rollouts' searches stopped on clock, the same time
fn do_sim_step(
    handle: u32,
    req_str: &str,
    now: impl Fn() -> f64,
    clock: endgame::Clock,
) -> Result<String, String> {
    let req = serde_json::from_str::<SimStepRequest>(req_str).map_err(err_to_str)?;
    let deadline = match req.ms {
        Some(ms) if ms >= 0.0 && ms.is_finite() => Some(now() + ms),
        Some(ms) => return Err(format!("ms: {ms} is not a time to run")),
        None => None,
    };
    // past what a clock holds, no time stops a search
    let until = (req.ms)
        .and_then(|ms| std::time::Duration::try_from_secs_f64(ms / 1000.0).ok())
        .and_then(|ms| clock().checked_add(ms))
        .map(|until| (clock, until));
    let iterations = match (req.iterations, deadline) {
        (Some(iterations), _) => iterations,
        (None, Some(_)) => u64::MAX,
        (None, None) => 0,
    };
    let pruning = pruning_of(&req)?;
    let memory = sim_memory(req.max_memory_mb)?;
    let mut sims = SIMS.lock().map_err(err_to_str)?;
    let sim = sims.live.get_mut(&handle).ok_or_else(|| no_sim(handle))?;
    if memory.is_some() {
        sim.memory = memory;
    }
    // the play to compare against, checked before any step
    let against = match (&req.against, req.against_id) {
        (Some(_), Some(_)) => return Err("give against or against_id, not both".into()),
        (Some(sim_play), None) => {
            let held = sim.held(sim_play).map_err(|e| format!("against: {e}"))?;
            Some(
                sim.candidates
                    .iter()
                    .position(|c| held.is(c))
                    .ok_or("against: not in the sim")?,
            )
        }
        (None, Some(id)) => Some(
            sim.candidates
                .iter()
                .position(|c| c.id == Some(id))
                .ok_or("against_id: not in the sim")?,
        ),
        (None, None) => None,
    };
    let stepped = sim.step(
        iterations,
        pruning,
        || deadline.is_some_and(|deadline| now() >= deadline),
        until,
    )?;
    try_json_kept(
        &sim.game_config,
        &sim.report(stepped, (against, req.prune_z), req.compact),
    )?
    .ok_or_else(|| OUT_OF_MEMORY.into())
}

// sim_top_up: the candidate to roll out on the iterations it missed, by its
// play or by its id (one, the other null), at most this many iterations (null:
// every one it missed), for at most this many milliseconds (null: no time
// limit)
#[derive(serde::Deserialize)]
struct SimTopUpRequest {
    #[serde(deserialize_with = "nullable")]
    play: Option<SimPlay>,
    #[serde(deserialize_with = "nullable")]
    id: Option<u32>,
    #[serde(deserialize_with = "nullable")]
    iterations: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    ms: Option<f64>,
}

// sim_top_up's answer: how many iterations it rolled the candidate out on, how
// many it was still not rolled out on, and what stopped it short ("iterations",
// "time", or "memory"; null where none is left)
#[derive(serde::Serialize)]
struct SimToppedUp {
    rolled: u64,
    left: u64,
    stopped: Option<&'static str>,
}

// a candidate rolled out on the iterations it missed, as SimToppedUp says
#[wasm_bindgen]
pub fn sim_top_up(sim: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_sim_top_up(sim, &req_str, step_clock)?)
}

fn do_sim_top_up(handle: u32, req_str: &str, now: impl Fn() -> f64) -> Result<String, String> {
    let req = serde_json::from_str::<SimTopUpRequest>(req_str).map_err(err_to_str)?;
    let deadline = match req.ms {
        Some(ms) if ms >= 0.0 && ms.is_finite() => Some(now() + ms),
        Some(ms) => return Err(format!("ms: {ms} is not a time to run")),
        None => None,
    };
    let mut sims = SIMS.lock().map_err(err_to_str)?;
    let sim = sims.live.get_mut(&handle).ok_or_else(|| no_sim(handle))?;
    let at = match (&req.play, req.id) {
        (Some(_), Some(_)) => return Err("give play or id, not both".into()),
        (Some(sim_play), None) => {
            let held = sim.held(sim_play).map_err(|e| format!("play: {e}"))?;
            (sim.candidates.iter())
                .position(|c| held.is(c))
                .ok_or("play: not in the sim")?
        }
        (None, Some(id)) => (sim.candidates.iter())
            .position(|c| c.id == Some(id))
            .ok_or("id: not in the sim")?,
        (None, None) => return Err("give play or id".into()),
    };
    let (rolled, left, stop) = sim.top_up(at, req.iterations.unwrap_or(u64::MAX), || {
        deadline.is_some_and(|deadline| now() >= deadline)
    })?;
    serde_json::to_string(&SimToppedUp {
        rolled,
        left,
        stopped: stop.map(|stop| stop.name()),
    })
    .map_err(err_to_str)
}

const STANDING_ABSENT: u8 = 0;
const STANDING_RUNNING: u8 = 1;
const STANDING_PAUSED: u8 = 2;

// what a change does to each play given
enum SimChange {
    Add,
    Remove,
    Pause,
    Resume,
}

// what a change does to each of a sim's candidates given: a change an
// endgame's roots take too, or a pin
enum CandidateChange {
    Of(SimChange),
    Pin,   // never pruned, a play not one made one as Add makes it
    Unpin, // pruned again as its results say
}

impl From<SimChange> for CandidateChange {
    fn from(change: SimChange) -> Self {
        Self::Of(change)
    }
}

// a play a change was given: as the sim holds it, as analyze lists a play,
// whether it was challenged off (said only when it was), and where it stood
// before the change ("absent" if not in the sim)
#[derive(serde::Serialize)]
struct SimChanged {
    play: kibitzer::JsonPlayWithEquity,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    challenged_off: bool,
    was: &'static str,
}

// a change to a sim's candidates: every play given is checked first, and one
// that is no play here refuses the whole change, naming it; then each changes
// as it can, one that cannot left as it is
fn do_sim_change(
    handle: u32,
    plays_str: &str,
    change: impl Into<CandidateChange>,
) -> Result<String, String> {
    let change = change.into();
    let sim_plays = serde_json::from_str::<Vec<SimPlay>>(plays_str).map_err(err_to_str)?;
    let mut sims = SIMS.lock().map_err(err_to_str)?;
    let sim = sims.live.get_mut(&handle).ok_or_else(|| no_sim(handle))?;
    let held = (sim_plays.iter().enumerate())
        .map(|(i, sim_play)| sim.held(sim_play).map_err(|e| format!("plays[{i}]: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let mut answer = Vec::with_capacity(held.len());
    for held in held {
        let at = sim.candidates.iter().position(|c| held.is(c));
        let was = at.map_or("absent", |at| sim.candidates[at].state.name());
        sim.change_candidate(
            &change,
            at,
            None,
            &held.play,
            held.challenged_off,
            held.static_equity,
        );
        answer.push(SimChanged {
            play: kibitzer::JsonPlayWithEquity {
                equity: held.static_equity,
                play: (&held.play).into(),
            },
            challenged_off: held.challenged_off,
            was,
        });
    }
    serde_json::to_string(&answer).map_err(err_to_str)
}

// plays, as a JSON array, made candidates, rolled out from the next iteration
// on; one already in the sim is left as it stands
#[wasm_bindgen]
pub fn sim_add(sim: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_sim_change(sim, &plays_str, SimChange::Add)?)
}

// candidates taken out, their rollouts forgotten
#[wasm_bindgen]
pub fn sim_remove(sim: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_sim_change(sim, &plays_str, SimChange::Remove)?)
}

// candidates kept, with their rollouts, but no longer rolled out
#[wasm_bindgen]
pub fn sim_pause(sim: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_sim_change(sim, &plays_str, SimChange::Pause)?)
}

// paused or pruned candidates rolled out again from the next iteration on
#[wasm_bindgen]
pub fn sim_resume(sim: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_sim_change(sim, &plays_str, SimChange::Resume)?)
}

// candidates never pruned until unpinned, a play not one made one as sim_add
// makes it, a pruned one rolled out again from the next iteration on
#[wasm_bindgen]
pub fn sim_pin(sim: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_sim_change(sim, &plays_str, CandidateChange::Pin)?)
}

// pinned candidates pruned again as their results say
#[wasm_bindgen]
pub fn sim_unpin(sim: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_sim_change(sim, &plays_str, CandidateChange::Unpin)?)
}

impl Sim {
    fn change_candidate(
        &mut self,
        change: &CandidateChange,
        at: Option<usize>,
        id: Option<u32>,
        play: &movegen::Play,
        challenged_off: bool,
        static_equity: f64,
    ) {
        self.drop_midway();
        match (change, at) {
            (CandidateChange::Of(SimChange::Add) | CandidateChange::Pin, None) => {
                self.candidates.push(SimCandidate {
                    id,
                    play: play.clone(),
                    challenged_off,
                    static_equity,
                    state: SimState::Running,
                    pinned: matches!(change, CandidateChange::Pin),
                    first_iter: self.iterations + 1,
                    wins: Vec::new(),
                    equities: Vec::new(),
                    objective: stats::Stats::new(),
                    equity: stats::Stats::new(),
                    spread: stats::Stats::new(),
                    leaves: stats::Stats::new(),
                    win: stats::Stats::new(),
                    plies: Vec::new(),
                    random_wins: Vec::new(),
                    random_equities: Vec::new(),
                })
            }
            (CandidateChange::Of(SimChange::Remove), Some(at)) => {
                self.candidates.remove(at);
            }
            (CandidateChange::Of(SimChange::Pause), Some(at)) => {
                self.candidates[at].state = SimState::Paused
            }
            (CandidateChange::Of(SimChange::Resume), Some(at)) => {
                self.candidates[at].state = SimState::Running
            }
            (CandidateChange::Pin, Some(at)) => {
                let candidate = &mut self.candidates[at];
                candidate.pinned = true;
                if candidate.state == SimState::Pruned {
                    candidate.state = SimState::Running;
                }
            }
            (CandidateChange::Unpin, Some(at)) => self.candidates[at].pinned = false,
            _ => {}
        }
    }

    fn equity_of_registered_play(
        &self,
        ps: &mut play_scorer::PlayScorer,
        play: &movegen::Play,
    ) -> Result<f64, String> {
        let score = match play {
            movegen::Play::Place { score, .. } => score.raw(),
            movegen::Play::Exchange { .. } => 0,
        };
        let equity = ps
            .compute_equity(
                &movegen::BoardSnapshot::new(
                    &self.game_state.board_tiles,
                    &self.game_config,
                    &movegen::Vocab::bare(&self.kwg.kwg),
                    &self.klv.klv,
                ),
                &self.game_state,
                play,
                move_filter::LEAVE_SCALE_DENOM,
                score,
            )
            .map_err(wolges_err)?;
        Ok(equity as f64 / equity::SCALE as f64)
    }
}

// return the previous state of each id in request order, from 0 for absent to
// 3 for pruned. Check all the ids before making any change.
fn do_sim_change_ids(
    handle: u32,
    ids: &[u32],
    change: impl Into<CandidateChange>,
) -> Result<Vec<u8>, String> {
    let change = change.into();
    use std::hash::BuildHasher;
    let mut sims = SIMS.lock().map_err(err_to_str)?;
    let sim = sims.live.get_mut(&handle).ok_or_else(|| no_sim(handle))?;
    let shared = shortlist::attached(&sim.shortlist)?.clone();
    let shortlist = shared.lock().map_err(err_to_str)?;
    for &id in ids {
        shortlist.play(id)?;
    }
    let mut before = Vec::new();
    before
        .try_reserve_exact(ids.len())
        .map_err(|_| OUT_OF_MEMORY)?;
    let rules = sim.game_config.clone();
    let adds = matches!(
        change,
        CandidateChange::Of(SimChange::Add) | CandidateChange::Pin
    );
    let mut room = if adds && !ids.is_empty() {
        sim.candidates
            .try_reserve(ids.len())
            .map_err(|_| OUT_OF_MEMORY)?;
        Some(Taken::<PlayScoreRoom>::from(&rules.play_score_rooms)?)
    } else {
        None
    };
    // each candidate's place by its id, and by its play's hash for one added
    // by play (no id, not challenged off), made once a call; the candidates
    // removed are taken out after the last id, so no place moves before then
    let hasher = fash::MyHasherDefault::default();
    let mut by_id = fash::MyHashMap::<u32, usize>::default();
    let mut by_hash = fash::MyHashMap::<u64, usize>::default();
    let mut removed = Vec::new();
    let places = sim.candidates.len() + ids.len();
    if by_id.try_reserve(places).is_err()
        || by_hash.try_reserve(places).is_err()
        || removed.try_reserve_exact(places).is_err()
    {
        return Err(OUT_OF_MEMORY.into());
    }
    for (at, c) in sim.candidates.iter().enumerate() {
        match c.id {
            Some(id) => {
                by_id.entry(id).or_insert(at);
            }
            None if !c.challenged_off => {
                by_hash.entry(hasher.hash_one(&c.play)).or_insert(at);
            }
            None => {}
        }
    }
    removed.resize(sim.candidates.len(), false);
    let by_play = |c: &SimCandidate, play: &movegen::Play| {
        c.id.is_none() && !c.challenged_off && c.play == *play
    };
    for &id in ids {
        let play = shortlist.play(id)?;
        let of_play = match by_hash.get(&hasher.hash_one(play)) {
            Some(&at) if by_play(&sim.candidates[at], play) => Some(at),
            // another play has its hash, or it has an id now: found by reading
            Some(_) => (sim.candidates.iter()).position(|c| by_play(c, play)),
            None => None,
        };
        let at = match (by_id.get(&id).copied(), of_play) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
        .filter(|&at| !removed[at]);
        before.push(at.map_or(0, |i| match sim.candidates[i].state {
            SimState::Running => 1,
            SimState::Paused => 2,
            SimState::Pruned => 3,
        }));
        let static_equity = match at {
            Some(i) => {
                sim.candidates[i].id = Some(id);
                by_id.entry(id).or_insert(i);
                sim.candidates[i].static_equity
            }
            None => match room.as_mut() {
                Some(room) => sim.equity_of_registered_play(&mut room.ps, play)?,
                None => 0.0,
            },
        };
        match (&change, at) {
            (CandidateChange::Of(SimChange::Remove), Some(at)) => removed[at] = true,
            (CandidateChange::Of(SimChange::Add) | CandidateChange::Pin, None) => {
                by_id.insert(id, sim.candidates.len());
                removed.push(false);
                sim.change_candidate(&change, at, Some(id), play, false, static_equity);
            }
            _ => sim.change_candidate(&change, at, Some(id), play, false, static_equity),
        }
    }
    if removed.contains(&true) {
        let mut taken_out = removed.iter();
        sim.candidates.retain(|_| !taken_out.next().unwrap());
    }
    Ok(before)
}

#[wasm_bindgen]
pub fn sim_add_ids(sim: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_sim_change_ids(sim, ids, SimChange::Add)?)
}

#[wasm_bindgen]
pub fn sim_remove_ids(sim: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_sim_change_ids(sim, ids, SimChange::Remove)?)
}

#[wasm_bindgen]
pub fn sim_pause_ids(sim: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_sim_change_ids(sim, ids, SimChange::Pause)?)
}

#[wasm_bindgen]
pub fn sim_resume_ids(sim: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_sim_change_ids(sim, ids, SimChange::Resume)?)
}

#[wasm_bindgen]
pub fn sim_pin_ids(sim: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_sim_change_ids(sim, ids, CandidateChange::Pin)?)
}

#[wasm_bindgen]
pub fn sim_unpin_ids(sim: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_sim_change_ids(sim, ids, CandidateChange::Unpin)?)
}

// a sim let go, with the tables it holds
#[wasm_bindgen]
pub fn sim_free(sim: u32) -> Result<(), JsValue> {
    Ok(do_sim_free(sim)?)
}

// sim_compare: the pruning z the two sims' steps are given (prune_z), which
// the comparison splits over the candidates it compares as a step splits it
// over those running, to tell a change beyond both sims' noise
#[derive(serde::Deserialize)]
struct SimCompareRequest {
    prune_z: f64,
}

// a statistic of one sim less the same of the other: the change in its mean,
// that change's standard error (the two sims' samples taken apart), their
// quotient (none where the error is 0), and whether that quotient is beyond
// the split z either way
#[derive(serde::Serialize)]
struct SimDiff {
    change: f64,
    error: f64,
    z: Option<f64>,
    beyond: bool,
}

fn sim_change(mine: &stats::Stats, others: &stats::Stats, noise_z: f64) -> SimDiff {
    let (change, error, z) = move_picker::unpaired_difference(mine, others);
    SimDiff {
        change,
        error,
        z,
        beyond: z.is_some_and(|z| z.abs() > noise_z),
    }
}

// a candidate of both sims: named as sim_step names it uncompact, and its
// chance to win and equity in the first sim less in the second
#[derive(serde::Serialize)]
struct SimCompared<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u32>,
    play: kibitzer::JsonPlayRefWithEquity<'a>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    challenged_off: bool,
    win: SimDiff,
    equity: SimDiff,
}

// sim_compare's answer: the z a change must pass, and each candidate of the
// first sim the second holds too, in the first's order
#[derive(serde::Serialize)]
struct SimComparison<'a> {
    noise_z: f64,
    candidates: SimComparedJson<'a>,
}

// each candidate of the first sim the second holds too, with the second's
fn shared_candidates<'a>(
    ours: &'a [SimCandidate],
    theirs: &'a [SimCandidate],
) -> impl Iterator<Item = (&'a SimCandidate, &'a SimCandidate)> {
    ours.iter().filter_map(move |c| {
        (theirs.iter())
            .find(|o| o.play == c.play && o.challenged_off == c.challenged_off)
            .map(|o| (c, o))
    })
}

// sim_compare's candidates, each as SimCompared, written from the two sims
struct SimComparedJson<'a> {
    ours: &'a [SimCandidate],
    theirs: &'a [SimCandidate],
    noise_z: f64,
}

impl serde::Serialize for SimComparedJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let noise_z = self.noise_z;
        serializer.collect_seq(shared_candidates(self.ours, self.theirs).map(|(c, o)| {
            SimCompared {
                id: c.id,
                play: kibitzer::JsonPlayRefWithEquity {
                    equity: c.static_equity,
                    play: (&c.play).into(),
                },
                challenged_off: c.challenged_off,
                win: sim_change(&c.win, &o.win, noise_z),
                equity: sim_change(&c.equity, &o.equity, noise_z),
            }
        }))
    }
}

// two sims' shared candidates compared, as a page compares a sim with the
// opponent's leave inferred to one with the opponent's racks random: the same
// position, list, and pins, each sim stepped as it is
#[wasm_bindgen]
pub fn sim_compare(sim: u32, other: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_sim_compare(sim, other, &req_str)?)
}

fn do_sim_compare(handle: u32, other: u32, req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<SimCompareRequest>(req_str).map_err(err_to_str)?;
    let sims = SIMS.lock().map_err(err_to_str)?;
    let sim = sims.live.get(&handle).ok_or_else(|| no_sim(handle))?;
    let theirs = sims.live.get(&other).ok_or_else(|| no_sim(other))?;
    let (ours, theirs) = (&sim.candidates[..], &theirs.candidates[..]);
    let shared = shared_candidates(ours, theirs).count();
    let noise_z = move_picker::z_among(req.prune_z, shared);
    serde_json::to_string(&SimComparison {
        noise_z,
        candidates: SimComparedJson {
            ours,
            theirs,
            noise_z,
        },
    })
    .map_err(err_to_str)
}

// sim_set: a change to a live sim's plies or to what the opponent holds, each
// as sim_new takes it (one left out stays as it was); the results so far stay,
// and the change counts from the next iteration on
#[derive(serde::Deserialize)]
struct SimSetRequest {
    #[serde(default, deserialize_with = "given")]
    plies: Option<Option<usize>>, // null: every ply to the game's end
    known: Option<Vec<u8>>,
    kept: Option<Vec<WeightedLeave>>,
    inferred: Option<u32>,
}

// a field given, null among the values it may take; one left out takes its
// default
fn given<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

// the sim after its change, as SimReport
#[wasm_bindgen]
pub fn sim_set(sim: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_sim_set(sim, &req_str)?)
}

fn do_sim_set(handle: u32, req_str: &str) -> Result<String, String> {
    let req = serde_json::from_str::<SimSetRequest>(req_str).map_err(err_to_str)?;
    let mut sims = SIMS.lock().map_err(err_to_str)?;
    let sim = sims.live.get_mut(&handle).ok_or_else(|| no_sim(handle))?;
    let num_players = sim.game_config.num_players() as usize;
    let turn = sim.game_state.turn as usize;
    let opponent = (turn + 1) % num_players;
    // checked before anything changes: the tiles unseen are the bag's and
    // every rack's but the mover's
    let held = if req.known.is_some() || req.kept.is_some() || req.inferred.is_some() {
        let mut unseen = vec![0u8; sim.game_config.alphabet().len() as usize];
        let others = (sim.game_state.players.iter().enumerate())
            .filter(|&(i, _)| i != turn)
            .flat_map(|(_, player)| player.rack.iter());
        for &tile in sim.game_state.bag.as_slice().iter().chain(others) {
            unseen[tile as usize] += 1;
        }
        Some(opponent_leaves(
            (
                req.known.unwrap_or_default(),
                req.kept.unwrap_or_default(),
                req.inferred,
            ),
            sim.game_state.players[opponent].rack.len(),
            &unseen,
        )?)
    } else {
        None
    };
    if let Some(plies) = req.plies {
        sim.plies = plies;
    }
    if req.plies.is_some() || held.is_some() {
        // prepared again from its start, as it was but for the change
        sim.drop_midway();
        let mut packed = sim.simmer.kept_leaves().to_vec();
        match held {
            Some(OpponentLeaves::Listed(known)) => {
                packed.push(simmer::KeptLeaves::listed(opponent as u8, &known))
            }
            Some(OpponentLeaves::Inferred(inferred)) => packed.push(simmer::KeptLeaves {
                player: opponent as u8,
                leaves: inferred.leaves,
                racks: inferred.racks,
            }),
            None => {}
        }
        let opponents_pass = sim.simmer.opponents_pass();
        if let Some(arm) = &mut sim.random {
            arm.simmer
                .prepare(
                    &sim.game_config,
                    &arm.pristine,
                    &simmer::SimChoices {
                        num_sim_plies: sim.plies.unwrap_or(usize::MAX),
                        report_win_prob: true,
                        kept_leaves: &[],
                        packed: &[],
                        opponents_pass,
                    },
                )
                .map_err(wolges_err)?;
        }
        sim.simmer
            .prepare(
                &sim.game_config,
                &sim.pristine,
                &simmer::SimChoices {
                    num_sim_plies: sim.plies.unwrap_or(usize::MAX),
                    report_win_prob: true,
                    kept_leaves: &[],
                    packed: &packed,
                    opponents_pass,
                },
            )
            .map_err(wolges_err)?;
    }
    serde_json::to_string(&sim.report((0, SimStop::Iterations), (None, None), false))
        .map_err(err_to_str)
}

fn do_sim_free(handle: u32) -> Result<(), String> {
    let mut sims = SIMS.lock().map_err(err_to_str)?;
    sims.live
        .remove(&handle)
        .map(|_| ())
        .ok_or_else(|| no_sim(handle))
}

// the bytes allocated and not yet freed, which an endgame's memory cap reads:
// a wasm's memory only grows, so its size says nothing of what is held once a
// solve's table is freed
static HELD: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

// the room the caps' growths under way have reserved, beside the bytes held
static RESERVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Counting;

thread_local! {
    // the bytes this thread's allocations may still take, held less freed:
    // all there are (usize::MAX, never counted down), unless a test sets it to
    // refuse this thread alone (refusing_from), whatever other threads hold
    static ROOM: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

// whether this thread may allocate size bytes: none past its room, and none
// that would overflow the count
#[inline(always)]
fn refused(size: usize) -> bool {
    size > ROOM.get() || held_bytes().checked_add(size).is_none()
}

// this thread's room less taken bytes and plus given ones, where it counts
#[inline(always)]
fn spend(taken: usize, given: usize) {
    let room = ROOM.get();
    if room != usize::MAX {
        ROOM.set((room - taken).saturating_add(given).min(usize::MAX - 1));
    }
}

// every allocation counted onto the bytes held as it is made and off as it is
// freed; refused past its thread's room, or where the count would overflow
unsafe impl std::alloc::GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
        if refused(layout.size()) {
            return std::ptr::null_mut();
        }
        let p = unsafe { std::alloc::System.alloc(layout) };
        if !p.is_null() {
            HELD.fetch_add(layout.size(), std::sync::atomic::Ordering::Relaxed);
            spend(layout.size(), 0);
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: std::alloc::Layout) -> *mut u8 {
        if refused(layout.size()) {
            return std::ptr::null_mut();
        }
        let p = unsafe { std::alloc::System.alloc_zeroed(layout) };
        if !p.is_null() {
            HELD.fetch_add(layout.size(), std::sync::atomic::Ordering::Relaxed);
            spend(layout.size(), 0);
        }
        p
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: std::alloc::Layout) {
        unsafe { std::alloc::System.dealloc(p, layout) };
        HELD.fetch_sub(layout.size(), std::sync::atomic::Ordering::Relaxed);
        spend(0, layout.size());
    }

    unsafe fn realloc(&self, p: *mut u8, layout: std::alloc::Layout, new_size: usize) -> *mut u8 {
        // the whole new size asked, as the old block is held until it moves
        if refused(new_size) {
            return std::ptr::null_mut();
        }
        let q = unsafe { std::alloc::System.realloc(p, layout, new_size) };
        if !q.is_null() {
            HELD.fetch_add(new_size, std::sync::atomic::Ordering::Relaxed);
            HELD.fetch_sub(layout.size(), std::sync::atomic::Ordering::Relaxed);
            spend(
                new_size.saturating_sub(layout.size()),
                layout.size().saturating_sub(new_size),
            );
        }
        q
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn held_bytes() -> usize {
    HELD.load(std::sync::atomic::Ordering::Relaxed)
}

// the bytes the wasm's allocator holds now
#[wasm_bindgen]
pub fn memory_held() -> f64 {
    held_bytes() as f64
}

// the bytes an endgame's or a sim's cap counts as held: the allocator's
fn page_memory() -> usize {
    held_bytes()
}

// the bytes of the wasm's whole linear memory, which only grows
#[cfg(target_arch = "wasm32")]
fn page_size() -> usize {
    core::arch::wasm32::memory_size(0) * 65536
}

// off a page, none
#[cfg(not(target_arch = "wasm32"))]
fn page_size() -> usize {
    0
}

// a cap of these bytes over a page of so many: the page's where it has grown
// past the cap, as a page never gives memory back, so what an endgame or a sim
// freed within it is the next one's to take
fn cap_bytes(cap: usize, page: usize) -> usize {
    cap.max(page)
}

// the page's clock as an endgame reads it: performance.now, as a sim's step's
fn page_clock() -> std::time::Duration {
    std::time::Duration::from_secs_f64(step_clock().max(0.0) / 1000.0)
}

// endgame_new: a position (rack, board, lexicon, rules, each player's score in
// points, the player to move, and the scoreless turns and the passes in a row
// so far), and the most memory the wasm may hold while it solves, in MiB. With
// none (null), the solver's table grows until the page refuses it more; a
// caller whose page may be refused sooner than it can cope with (a phone's
// browser) gives one. With a tile in the bag the rack is full and the position
// holds the tiles known to be on the opponent's rack ([] for none); with two
// or more, the model and the exchanges below are the position's too
#[derive(serde::Deserialize)]
struct EndgameNewRequest {
    #[serde(deserialize_with = "nullable")]
    shortlist: Option<u32>,
    #[serde(deserialize_with = "nullable")]
    root_ids: Option<Vec<u32>>,
    rack: Vec<u8>,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    lexicon: String,
    rules: String,
    scores: Vec<i32>,
    turn: u8,
    zero_turns: u16,
    pass_turns: u16,
    known: Vec<u8>,
    #[serde(deserialize_with = "nullable")]
    max_memory_mb: Option<usize>,
    #[serde(deserialize_with = "nullable")]
    root_moves: Option<Vec<kibitzer::JsonPlay>>,
    // the solver's table from the start, in MiB (none or 0: it grows from one
    // bucket), held to half of max_memory_mb, as a growing table holds its old
    // buckets beside the new ones
    #[serde(deserialize_with = "nullable")]
    reserve_mb: Option<usize>,
    // the lexicon is already this board's prune (build_kbwg's), taken as it
    // is: never pruned again
    pruned: bool,
    // with a tile in the bag: what each player knows once the first move is
    // made ("info_sets", "determinized", "random_draws", "adversarial", or
    // "cooperative", wolges's PegModel; no default), and with two tiles or
    // more the exchanges each player has made
    #[serde(deserialize_with = "nullable")]
    model: Option<String>,
    #[serde(deserialize_with = "nullable")]
    exchanges: Option<[i16; 2]>,
    // with a tile in the bag, how many tiles the mover holds more than rack,
    // which no one knows, taken off the tiles the mover cannot see as the
    // opponent's are (0: the rack is full)
    mover_unknown: usize,
    // an endgame whose table this one takes, and its graph when this board
    // holds every tile of its board, the bag empty or not in either
    #[serde(deserialize_with = "nullable")]
    warm_from: Option<u32>,
    // with two tiles or more in the bag, part k of n: the search values only
    // the splits whose index is k mod n, so n endgames (a page's workers), one
    // a part, value every split between them once; each candidate's draws of
    // all n, weighed by their counts, are the whole search's
    #[serde(deserialize_with = "nullable")]
    part: Option<[usize; 2]>,
    // with two tiles or more in the bag, whether the search's early passes
    // value every move fast by its equity where a line still leaves tiles in
    // the bag (each such value an estimate, the answer then not exact), later
    // passes refining them to exact; off unless asked
    estimates: bool,
    #[serde(deserialize_with = "nullable")]
    cuts: Option<bool>,
}

// endgame_step: at most this many milliseconds (none: no limit); 0 reads the
// last answer. With an empty bag, first_moves_ms asks for every first move's
// value too, on the table the steps kept, in at most that many milliseconds
// more. With two tiles or more in the bag, draws_of asks for the draws of the
// candidate it names (DrawsOf). brief asks for the answer's state alone: no
// candidates, draws, tiles, or line, unless draws_of or candidates_range asks.
// candidates_range [from, to] gives only the candidates from the first to
// before the second (each past the last read as the last) and
// candidates_total, how many there are in all, and the candidate draws_of
// names, when it is not among them, as drawn; the search is the same
#[derive(serde::Deserialize)]
struct EndgameStepRequest {
    #[serde(deserialize_with = "nullable")]
    ms: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    priority: Option<Vec<kibitzer::JsonPlay>>,
    #[serde(deserialize_with = "nullable")]
    first_moves_ms: Option<f64>,
    #[serde(deserialize_with = "nullable")]
    draws_of: Option<DrawsOf>,
    // with draws_of, its rows from the first given to before the second
    #[serde(deserialize_with = "nullable")]
    draws_range: Option<[usize; 2]>,
    // with draws_of, each row's drawn from the first given to before the
    // second
    #[serde(deserialize_with = "nullable")]
    drawn_range: Option<[usize; 2]>,
    #[serde(deserialize_with = "nullable")]
    candidates_range: Option<[usize; 2]>,
    brief: bool,
}

// the candidate draws_of names, as read before the step's solve: its index, or
// its play with the id or the JSON that named it
enum DrawsNamed {
    Index(usize),
    Id(u32, movegen::Play),
    Play(String, movegen::Play),
}

// the candidate draws_of names, by one of these
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum DrawsOf {
    // its index in the answer's candidates
    Index(usize),
    Id { id: u32 },
    // its play, as a candidate's play reads
    Play(kibitzer::JsonPlay),
}

// endgame_step's answer with only some of its candidates, the count of all,
// and the candidate draws_of names when it is not among them
#[derive(serde::Serialize)]
struct EndgamePage<'a> {
    #[serde(flatten)]
    answer: &'a EndgameAnswer,
    #[serde(skip_serializing_if = "Option::is_none")]
    candidates_total: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    drawn: Option<EndgameDrawn>,
}

// a candidate with its draws, outside the candidates a page lists, and its
// index in them all
#[derive(serde::Serialize)]
struct EndgameDrawn {
    index: usize,
    #[serde(flatten)]
    candidate: EndgameCandidate,
}

// an answer as JSON with only the candidates it holds in the range, the list
// kept whole
fn page_json(answer: &mut EndgameAnswer, range: [usize; 2]) -> Result<String, String> {
    let mut all = answer.candidates.take();
    let total = all.as_ref().map(Vec::len);
    let [from, to] = range.map(|at| at.min(total.unwrap_or(0)));
    let to = to.max(from);
    let after = all.as_mut().map(|all| all.split_off(to));
    answer.candidates = all.as_mut().map(|all| all.split_off(from));
    let json = serde_json::to_string(&EndgamePage {
        answer,
        candidates_total: total,
        drawn: None,
    });
    if let (Some(all), Some(shown), Some(after)) = (&mut all, answer.candidates.take(), after) {
        all.extend(shown);
        all.extend(after);
    }
    answer.candidates = all;
    json.map_err(err_to_str)
}

// endgame_step's answer when brief: its fields of the state, as they are
#[derive(serde::Serialize)]
struct EndgameBrief<'a> {
    bag: usize,
    steps: u64,
    nodes: u64,
    exact: bool,
    play: &'a Option<kibitzer::JsonPlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
    spread: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    win: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endgames: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    moves: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth_in_progress: Option<Option<i8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    out_of_memory_in: Option<&'static str>,
    stopped: Option<&'static str>,
}

// a ply of an endgame's line: the play, and its mover's gain on the other from
// there to the game's end, in points
#[derive(serde::Serialize)]
struct EndgamePly {
    play: kibitzer::JsonPlay,
    value: f64,
}

// tiles the bag may hold: the deals that give them, the play's gain if they
// are the bag's, in points, and its chance to win then; with the random_draws
// model, the tiles the play then draws, each draw with the same (drawn: its
// deals within the set, its gain, its chance)
#[derive(serde::Serialize)]
struct EndgameBagDraw {
    tiles: Vec<u8>,
    #[serde(serialize_with = "exact_count")]
    count: endgame::BigInt,
    value: f64,
    win: f64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drawn: Vec<EndgameBagDraw>,
    // of a set under draws_of: how many draws its whole drawn holds
    // (drawn_range pages them)
    #[serde(skip_serializing_if = "Option::is_none")]
    drawn_total: Option<usize>,
}

// a play the search valued: the share of the deals it wins (a tie counted
// half; with an empty bag, 1, a half, or 0 by the lead it ends with) and its
// mean gain, in points; with one tile in the bag, its gain for each tile the
// bag may be; with two or more, for each set it may hold; and whether its
// value is exact
#[derive(serde::Serialize)]
struct EndgameCandidate {
    play: kibitzer::JsonPlay,
    win: Option<f64>,
    value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    draws: Option<Vec<EndgameBagDraw>>,
    // with two or more in the bag, the deals its draws count
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "exact_count_of"
    )]
    deals: Option<endgame::BigInt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    won: Option<Option<f64>>, // of those, the deals won, a tie counted half
    // with two or more in the bag, the bag orders, the orders the bag may be
    // drawn in over those deals (EndgameSolver's PegBagProgress::bag_orders),
    // and of those, the bag orders it wins, a tie counted half (null until
    // valued)
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "exact_count_of"
    )]
    bag_orders: Option<endgame::BigInt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bag_orders_won: Option<Option<f64>>,
    // under a reply model (adversarial, cooperative), both walked at once: of
    // the bag orders, those it wins under each, a tie counted half (null until
    // valued)
    #[serde(skip_serializing_if = "Option::is_none")]
    bag_orders_won_adversarial: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bag_orders_won_cooperative: Option<Option<f64>>,
    // those orders as the exact whole numbers they are twice (a win two, a tie
    // one), null until valued
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "exact_count_of_valued"
    )]
    bag_orders_won_adversarial_halves: Option<Option<endgame::BigInt>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "exact_count_of_valued"
    )]
    bag_orders_won_cooperative_halves: Option<Option<endgame::BigInt>>,
    // with draws_of: the rows its whole draws hold (draws_range pages them)
    #[serde(skip_serializing_if = "Option::is_none")]
    draws_total: Option<usize>,
    exact: bool,
    // the bag search stopped valuing it once it could not win as often as the
    // best: win is then its most, value null
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cut: bool,
}

// a count written as the exact number it is
fn exact_count<S: serde::Serializer>(
    count: &endgame::BigInt,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match count.to_i128() {
        Some(count) => serializer.serialize_i128(count),
        None => exact_count_wide(count, serializer),
    }
}

#[cold]
fn exact_count_wide<S: serde::Serializer>(
    count: &endgame::BigInt,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::Serialize;
    serde_json::value::RawValue::from_string(count.to_string())
        .map_err(serde::ser::Error::custom)?
        .serialize(serializer)
}

fn exact_count_of<S: serde::Serializer>(
    count: &Option<endgame::BigInt>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match count {
        Some(count) => exact_count(count, serializer),
        None => serializer.serialize_none(),
    }
}

fn exact_count_of_valued<S: serde::Serializer>(
    count: &Option<Option<endgame::BigInt>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match count {
        Some(Some(count)) => exact_count(count, serializer),
        _ => serializer.serialize_none(),
    }
}

// a move's splits with two or more in the bag, as the page reads them, each
// with the draws the move makes there where the model has them
fn bag_draws(
    rows: endgame::PegBagRows,
    lead: f64,
    drawn_range: Option<[usize; 2]>,
) -> Vec<EndgameBagDraw> {
    (rows.hypotheses.into_iter().zip(rows.wins).zip(rows.draws))
        .map(|(((tiles, count, margin), win), draws)| {
            let total = draws.len();
            let [from, to] = drawn_range.unwrap_or([0, total]).map(|at| at.min(total));
            EndgameBagDraw {
                tiles,
                count,
                value: points(margin) - lead,
                win,
                drawn: (draws.into_iter())
                    .skip(from)
                    .take(to.saturating_sub(from))
                    .map(|draw| EndgameBagDraw {
                        tiles: draw.tiles,
                        count: draw.ways,
                        value: points(draw.margin) - lead,
                        win: draw.win,
                        drawn: Vec::new(),
                        drawn_total: None,
                    })
                    .collect(),
                drawn_total: Some(total),
            }
        })
        .collect()
}

// endgame_step's answer: the bag's tiles, the steps that solved and the nodes
// they searched, whether the answer is the endgame's own (the solve finished),
// the play to make and its gain for the side to move to the game's end (none
// before a step solved), and the lead it then ends with, in points; with an
// empty bag the depth searched and the line; with tiles in it the share of the
// deals the play wins, the endgames searched, the moves its pass has valued of
// all it values, and the gain for each tile the bag may be (one tile), or
// every play valued, best first, each with its deals (two or more: a play's
// draws, the best's too, come by draws_of)
#[derive(serde::Serialize)]
struct EndgameAnswer {
    bag: usize,
    steps: u64,
    nodes: u64,
    exact: bool,
    play: Option<kibitzer::JsonPlay>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
    spread: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    depth: Option<i8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<Vec<EndgamePly>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    win: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    candidates: Option<Vec<EndgameCandidate>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endgames: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    moves: Option<[usize; 2]>,
    // with tiles in the bag, the depth of the pass under way, which moves
    // counts (127 for a pass to the end); null before the search began and
    // once it is done
    #[serde(skip_serializing_if = "Option::is_none")]
    depth_in_progress: Option<Option<i8>>,
    // the part of the search it is, k of n (endgame_new's part)
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<[usize; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    out_of_memory_in: Option<&'static str>,
    stopped: Option<&'static str>, // "time" or "memory": what stopped it short
}

// what stopped a step's search short of the game's end, none if nothing did
fn stopped_by(exact: bool, out_of_memory: bool) -> Option<&'static str> {
    if exact {
        None
    } else if out_of_memory {
        Some("memory")
    } else {
        Some("time")
    }
}

// an endgame a caller steps and frees: its rules and its own word graph, of
// the lexicon's words its board can still take, as wolges's endgame command
// prunes its graph (each held here at one address, for the solver's table to
// be given back to, so the lexicon's name may be evicted while it lives), the
// position (the board, the side to move's rack, the tiles it cannot see with
// each one's count, how many are in the bag, the player to move, its lead in
// millipoints, and the passes and scoreless turns before it), the memory cap,
// the solver's table between steps, with tiles in the bag the search so far
// (one tile's, or two or more's), and the last answer
struct Endgame {
    shortlist: Option<shortlist::Shared>,
    priority: Option<std::sync::Arc<[movegen::Play]>>,
    game_config: std::sync::Arc<CachedRules>,
    kwg: std::sync::Arc<EndgameGraph>, // with its run letters, found as it was made
    lexicon: String,                   // the lexicon its graph was pruned from
    rules: String,                     // and the rules it was asked of
    board_tiles: Vec<u8>,
    rack: Vec<u8>,
    unseen: Vec<u8>,
    in_bag: bool,
    bag: usize,
    peg_bag: Option<endgame::PegBagProgress<true>>,
    root_moves: Option<endgame::RootMoves>,
    root_plays: Vec<movegen::Play>, // an empty bag's root moves, made at its first change
    steered: Vec<(movegen::Play, u8)>, // those not running
    running: Option<Option<endgame::RootMoves>>, // the rest, once one is not: none if none
    keep_first_moves: bool,
    turn: u8,
    lead: i32,
    scores: [i32; 2], // each player's, in points, as endgame_new took them
    pass_turns: u16,
    zero_turns: u16,
    max_memory: Option<usize>,
    page: fn() -> usize, // the page's memory, which the cap is at least
    reserve: usize,      // the table's bytes a first step reserves, 0 for none
    table: Option<endgame::KeptTable>,
    // the solver earlier steps kept, taken apart from what it borrows
    solver: Option<endgame::KeptSolver<kwg::Node24, u32, false, false, true>>,
    finished: Option<(i8, equity::Equity)>, // an empty bag's deepest pass done, its value
    nodes: u64,                             // the nodes an empty bag's steps searched
    answer: EndgameAnswer,
    orders: Vec<endgame::PegOrderResults>, // walked since the last step
}

impl EndgameAnswer {
    // whether an empty bag's answer gives way to a later step's: the step's is
    // exact, or deeper, or at its depth worth more (a play the step proved
    // better); a step deepens on from the depth the steps before it finished,
    // and one stopped in its first pass answers from that depth
    fn gives_way_to(&self, step: &EndgameAnswer) -> bool {
        self.play.is_none()
            || step.exact
            || step.depth > self.depth
            || (step.depth == self.depth && step.value > self.value)
    }

    // a later step's answer taken when this one gives way to it, always with a
    // tile in the bag (its search resumes, so its answer only deepens); the
    // depth never falls, as an exact answer may come from a shallower search
    // than one before it, the table holding what that one finished. Otherwise
    // only its counts of steps and nodes are taken
    fn take(&mut self, step: EndgameAnswer, in_bag: bool) {
        if in_bag || self.gives_way_to(&step) {
            let depth = step.depth.max(self.depth);
            *self = EndgameAnswer { depth, ..step };
        } else {
            self.steps = step.steps;
            self.nodes = step.nodes;
        }
    }
}

// the endgames made, by handle; a handle is never used twice
#[derive(Default)]
struct Endgames {
    made: u32,
    live: fash::MyHashMap<u32, Endgame>,
}

static ENDGAMES: std::sync::LazyLock<std::sync::Mutex<Endgames>> =
    std::sync::LazyLock::new(Default::default);

fn no_endgame(handle: u32) -> String {
    format!("endgame {handle}: none such, or freed")
}

fn points(equity: equity::Equity) -> f64 {
    equity.raw() as f64 / equity::SCALE as f64
}

// an endgame's graph: the one pruned for it, with its run letters, or, where a
// cap had not room for the prune, its lexicon's own, held as the lexicon is
// and with none, which gives the same answers, only slower
enum EndgameGraph {
    Pruned(kwg::RunGraph<kwg::Node24>),
    Lexicon(std::sync::Arc<CachedKwg>, kwg::RunBits),
}

impl EndgameGraph {
    fn of_lexicon(lexicon: std::sync::Arc<CachedKwg>) -> Self {
        let none = lexicon.kwg.run_bits_if(|_| false);
        Self::Lexicon(lexicon, none)
    }

    fn kwg(&self) -> &std::sync::Arc<Kwg> {
        match self {
            Self::Pruned(graph) => graph.kwg(),
            Self::Lexicon(lexicon, _) => &lexicon.kwg,
        }
    }

    fn run_letters(&self) -> Result<kwg::RunLetters<'_>, String> {
        match self {
            Self::Pruned(graph) => Ok(graph.run_letters()),
            Self::Lexicon(lexicon, none) => none.of(&lexicon.kwg).map_err(wolges_err),
        }
    }
}

// a step's solver: the one earlier steps kept, else one made within the step's
// cap, none where it has no room
macro_rules! step_solver {
    ($endgame: expr, $vocab: expr, $memory: expr) => {
        match $endgame.solver.take() {
            Some(kept) => endgame::EndgameSolver::with_kept(
                &$endgame.game_config,
                $vocab,
                $endgame.kwg.run_letters()?,
                kept,
            )
            .map(Some),
            None => match $endgame.game_config.own_generator_within($memory)? {
                Some(movegen) => endgame::EndgameSolver::<
                    kwg::Node24,
                    kwg::Node24,
                    true,
                    u32,
                    false,
                    false,
                >::with_generator_within(
                    &$endgame.game_config,
                    $vocab,
                    $endgame.kwg.run_letters()?,
                    movegen,
                    (&$endgame.game_config.no_leaves, $memory),
                ),
                None => Ok(None),
            },
        }
        .map_err(wolges_err)?
    };
}

impl Endgame {
    // the step's cap, held as memory counts it (none: no cap)
    fn cap(&self, memory: fn() -> usize) -> Option<endgame::MemoryLimit> {
        (self.max_memory).map(|bytes| endgame::MemoryLimit {
            bytes: cap_bytes(bytes, (self.page)()),
            held: memory,
            reserved: Some(&RESERVED),
        })
    }

    // the table's bytes a first step reserves: under a cap, no more than half
    // the room it leaves, as a growing table holds its old buckets beside the
    // new ones, so the reserving never passes it
    fn reserve_in(&self, memory: fn() -> usize) -> usize {
        self.max_memory.map_or(self.reserve, |bytes| {
            self.reserve
                .min(cap_bytes(bytes, (self.page)()).saturating_sub(memory()) / 2)
        })
    }

    // a valued move's rows, of the splits from..to, valued again on the table
    // earlier steps kept as the steps valued them, under the memory cap; or
    // why some are missing
    fn draws(
        &mut self,
        play: &movegen::Play,
        rows: std::ops::Range<usize>,
        clock: endgame::Clock,
        memory: fn() -> usize,
    ) -> Result<Result<endgame::PegBagRows, endgame::PegBagRowsMissing>, String> {
        let cap = self.cap(memory);
        let Some(progress) = self.peg_bag.as_mut() else {
            return Err("draws_of: only with tiles in the bag".into());
        };
        let vocab = movegen::Vocab::bare(self.kwg.kwg());
        let Some(mut solver) = step_solver!(self, &vocab, cap.clone()) else {
            return Ok(Err(endgame::PegBagRowsMissing::Stopped {
                out_of_memory: true,
            }));
        };
        if let Some(table) = self.table.take()
            && solver.give_table(table).is_err()
        {
            return Err("endgame: its table belongs to other tables".into());
        }
        // shaped as a step's limits, which always have a time, but with no end
        let limits = endgame::Limits {
            time: Some(std::time::Duration::MAX),
            states: None,
            memory: cap,
            clock: Some(clock),
            stop: None,
        };
        let found = solver.peg_bag_rows(progress, play, rows, &limits);
        self.table = Some(solver.take_table());
        self.solver = Some(solver.into_kept());
        found.map_err(wolges_err)
    }

    // with tiles in the bag, a play's line to the game's end for one order of
    // the bag (EndgameSolver::peg_line), on the table earlier steps kept,
    // under the memory cap and in at most ms on the clock (none: no limit);
    // none where a limit stopped it, with whether the cap did, the line asked
    // again going on where it stopped
    fn line(
        &mut self,
        play: &movegen::Play,
        order: &[u8],
        (ms, clock): (Option<f64>, endgame::Clock),
        memory: fn() -> usize,
    ) -> Result<(Option<endgame::PegLine>, bool), String> {
        let cap = self.cap(memory);
        let Some(progress) = self.peg_bag.as_mut() else {
            return Err("endgame_line: only with tiles in the bag".into());
        };
        let vocab = movegen::Vocab::bare(self.kwg.kwg());
        let Some(mut solver) = step_solver!(self, &vocab, cap.clone()) else {
            return Ok((None, true));
        };
        if let Some(table) = self.table.take()
            && solver.give_table(table).is_err()
        {
            return Err("endgame: its table belongs to other tables".into());
        }
        let limits = endgame::Limits {
            time: ms.map(|ms| std::time::Duration::from_secs_f64(ms / 1000.0)),
            states: None,
            memory: cap,
            clock: Some(clock),
            stop: None,
        };
        let found = solver.peg_line(progress, play, order, &limits);
        self.table = Some(solver.take_table());
        self.solver = Some(solver.into_kept());
        match found.map_err(wolges_err)? {
            Ok(line) => Ok((Some(line), false)),
            Err(stop) => Ok((None, matches!(stop, endgame::Stop::Memory))),
        }
    }

    // with tiles in the bag, a play's results over the grouped bag orders of
    // its class at (EndgameSolver::peg_orders), walked on from those walked
    // before since the last step, on the table earlier steps kept, under the
    // memory cap: where they are kept (none where the cap refused the walk
    // room), and, where a limit stopped the walk, whether the cap did
    fn bag_orders(
        &mut self,
        play: &movegen::Play,
        at: std::ops::Range<usize>,
        clock: endgame::Clock,
        memory: fn() -> usize,
        time: Option<std::time::Duration>,
    ) -> Result<(Option<usize>, Option<bool>), String> {
        let cap = self.cap(memory);
        let Some(progress) = self.peg_bag.as_mut() else {
            return Err("endgame_bag_orders: only with tiles in the bag".into());
        };
        let vocab = movegen::Vocab::bare(self.kwg.kwg());
        let Some(mut solver) = step_solver!(self, &vocab, cap.clone()) else {
            return Ok((None, Some(true)));
        };
        if let Some(table) = self.table.take()
            && solver.give_table(table).is_err()
        {
            return Err("endgame: its table belongs to other tables".into());
        }
        let limits = endgame::Limits {
            time,
            states: None,
            memory: cap,
            clock: Some(clock),
            stop: None,
        };
        let kept = (self.orders.iter()).position(|kept| kept.play.as_ref() == Some(play));
        let kept = kept.unwrap_or_else(|| {
            self.orders.push(endgame::PegOrderResults::NONE);
            self.orders.len() - 1
        });
        let found = solver.peg_orders(progress, play, at, &limits, &mut self.orders[kept]);
        self.table = Some(solver.take_table());
        self.solver = Some(solver.into_kept());
        match found.map_err(wolges_err)? {
            Ok(_) => Ok((Some(kept), None)),
            Err(stop) => Ok((Some(kept), Some(matches!(stop, endgame::Stop::Memory)))),
        }
    }

    // the play at a place in the answer's candidates (listed's order): the
    // moves valued, best first, then the rest
    fn candidate(&self, index: usize) -> Option<movegen::Play> {
        let progress = self.peg_bag.as_ref()?;
        let valued = progress.answer_total();
        if index < valued {
            let found = progress.answer_moves(index..index + 1);
            return found.first().map(|valued| valued.play.clone());
        }
        progress.answer_unvalued().nth(index - valued).cloned()
    }

    // with tiles in the bag, the answer's candidates at the places given, best
    // first, from the search; with two or more, the one at the place draws
    // names takes those draws, of so many rows
    fn listed(
        &self,
        places: std::ops::Range<usize>,
        draws: Option<(usize, Vec<EndgameBagDraw>, usize)>,
    ) -> Vec<EndgameCandidate> {
        let lead = points(equity::Equity::new(self.lead));
        let Some(progress) = self.peg_bag.as_ref() else {
            return Vec::new();
        };
        let (_, deals) = progress.splits();
        let deals_f64 = deals.as_f64();
        let bag_orders = progress.bag_orders();
        let bag_orders_f64 = bag_orders.as_f64();
        let replies = progress.walks_both_replies();
        let from = places.start;
        // the moves valued, best first, then those not yet valued, each with
        // its win, value, and wins null
        let valued_total = progress.answer_total();
        // their places in the range, counted from the first of them
        let unvalued =
            places.start.saturating_sub(valued_total)..places.end.saturating_sub(valued_total);
        // each valued move's bag orders won a whole or half count, rounded so
        // from the share's sum
        let mut listed = (progress.answer_moves(places.clone()).into_iter())
            .map(|valued| EndgameCandidate {
                play: (&valued.play).into(),
                win: Some(valued.win_pct),
                value: (valued.expected_margin).map(|margin| points(margin) - lead),
                draws: None,
                deals: Some(deals.clone()),
                won: Some(Some(valued.win_pct * deals_f64)),
                bag_orders: Some(bag_orders.clone()),
                bag_orders_won: Some(Some((valued.win_pct * bag_orders_f64 * 2.0).round() / 2.0)),
                bag_orders_won_adversarial: replies.then_some(
                    (valued.adversarial_won_halves.as_ref()).map(|halves| halves.as_f64() / 2.0),
                ),
                bag_orders_won_cooperative: replies.then_some(
                    (valued.cooperative_won_halves.as_ref()).map(|halves| halves.as_f64() / 2.0),
                ),
                bag_orders_won_adversarial_halves: replies.then_some(valued.adversarial_won_halves),
                bag_orders_won_cooperative_halves: replies.then_some(valued.cooperative_won_halves),
                draws_total: None,
                exact: valued.exact,
                cut: valued.cut,
            })
            .collect::<Vec<_>>();
        let unvalued = (progress.answer_unvalued())
            .skip(unvalued.start)
            .take(unvalued.len());
        listed.extend(unvalued.map(|play| EndgameCandidate {
            play: play.into(),
            win: None,
            value: None,
            draws: None,
            deals: Some(deals.clone()),
            won: Some(None),
            bag_orders: Some(bag_orders.clone()),
            bag_orders_won: Some(None),
            bag_orders_won_adversarial: replies.then_some(None),
            bag_orders_won_cooperative: replies.then_some(None),
            bag_orders_won_adversarial_halves: replies.then_some(None),
            bag_orders_won_cooperative_halves: replies.then_some(None),
            draws_total: None,
            exact: false,
            cut: false,
        }));
        if let Some((at, draws, rows)) = draws
            && let Some(candidate) = at.checked_sub(from).and_then(|at| listed.get_mut(at))
        {
            candidate.draws = Some(draws);
            candidate.draws_total = Some(rows);
        }
        listed
    }

    // the answer as JSON, its candidates listed from the search with tiles in
    // the bag (listed)
    fn answer_json(
        &mut self,
        draws: Option<(usize, Vec<EndgameBagDraw>, usize)>,
    ) -> Result<String, String> {
        if self.peg_bag.is_none() {
            return serde_json::to_string(&self.answer).map_err(err_to_str);
        }
        let listed = self.listed(0..usize::MAX, draws);
        let kept = self.answer.candidates.replace(listed);
        let json = serde_json::to_string(&self.answer);
        self.answer.candidates = kept;
        json.map_err(err_to_str)
    }

    // the answer as JSON with only its candidates in the range, and how many
    // there are in all (as answer_json lists them); the one with the draws
    // given comes as drawn when it is not in the range
    fn answer_page(
        &mut self,
        range: [usize; 2],
        draws: Option<(usize, Vec<EndgameBagDraw>, usize)>,
    ) -> Result<String, String> {
        let Some(progress) = &self.peg_bag else {
            return page_json(&mut self.answer, range);
        };
        let total = progress.answer_total() + progress.answer_unvalued().count();
        let [from, to] = range.map(|at| at.min(total));
        let places = from..to.max(from);
        let (inside, outside) = match draws {
            Some(draws) if places.contains(&draws.0) => (Some(draws), None),
            draws => (None, draws),
        };
        let drawn = outside.and_then(|draws| {
            let index = draws.0;
            let candidate = self
                .listed(index..index.saturating_add(1), Some(draws))
                .pop()?;
            Some(EndgameDrawn { index, candidate })
        });
        let listed = self.listed(places, inside);
        let kept = self.answer.candidates.replace(listed);
        let json = serde_json::to_string(&EndgamePage {
            answer: &self.answer,
            candidates_total: Some(total),
            drawn,
        });
        self.answer.candidates = kept;
        json.map_err(err_to_str)
    }

    // the candidate draws_of names, read as far as the step's solve cannot
    // change it, its play taken from the shortlist or decoded
    fn draws_named(&self, draws_of: DrawsOf) -> Result<DrawsNamed, String> {
        Ok(match draws_of {
            DrawsOf::Index(i) => DrawsNamed::Index(i),
            DrawsOf::Id { id } => {
                let shared = shortlist::attached(&self.shortlist)?;
                let shortlist = shared.lock().map_err(err_to_str)?;
                DrawsNamed::Id(id, shortlist.play(id)?.clone())
            }
            DrawsOf::Play(play) => {
                let decoded = decode_json_play(&play).map_err(|e| format!("draws_of: {e}"))?;
                DrawsNamed::Play(serde_json::to_string(&play).map_err(err_to_str)?, decoded)
            }
        })
    }

    // the place in the answer's candidates of the one draws_of names
    fn place_of(&self, named: DrawsNamed) -> Result<usize, String> {
        match named {
            DrawsNamed::Index(i) => Ok(i),
            DrawsNamed::Id(id, play) => self
                .draws_place(&play)
                .0
                .ok_or_else(|| format!("draws_of: shortlist move {id} has no draws")),
            DrawsNamed::Play(json, play) => {
                let (at, total) = self.draws_place(&play);
                at.ok_or_else(|| {
                    format!("draws_of: {json} is no candidate of the {total} with draws")
                })
            }
        }
    }

    fn draws_place(&self, play: &movegen::Play) -> (Option<usize>, usize) {
        if let Some(progress) = self.peg_bag.as_ref() {
            return (progress.answer_place(play), progress.answer_total());
        }
        (None, 0)
    }

    // the side to move's rack and the other's, by player
    fn racks(&self) -> [Vec<u8>; 2] {
        let mut racks = [Vec::new(), Vec::new()];
        racks[self.turn as usize].extend_from_slice(&self.rack);
        racks[1 - self.turn as usize].extend(
            (0u8..)
                .zip(&self.unseen)
                .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize)),
        );
        racks
    }

    // with an empty bag, a root move's change, as a sim's candidate's: what it
    // was before (absent for a play that is no root move)
    fn change_root(
        &mut self,
        play: &movegen::Play,
        change: &SimChange,
        memory: fn() -> usize,
    ) -> Result<u8, String> {
        if self.root_plays.is_empty() {
            let cap = self.cap(memory);
            let vocab = movegen::Vocab::bare(self.kwg.kwg());
            let Some(mut solver) = step_solver!(self, &vocab, cap.clone()) else {
                return Err(OUT_OF_MEMORY.into());
            };
            let racks = self.racks();
            solver.init_after_scoreless_turns(
                &self.board_tiles,
                [&racks[0], &racks[1]],
                self.pass_turns,
                self.zero_turns,
            );
            let plays = solver.root_plays(self.turn, &mut self.root_moves);
            self.solver = Some(solver.into_kept());
            self.root_plays = plays.map_err(wolges_err)?.ok_or(OUT_OF_MEMORY)?;
        }
        if !self.root_plays.contains(play) {
            return Ok(STANDING_ABSENT);
        }
        let listed = self.steered.iter().position(|(other, _)| other == play);
        let was = listed.map_or(STANDING_RUNNING, |k| self.steered[k].1);
        let now = match change {
            SimChange::Add if was == STANDING_ABSENT => STANDING_RUNNING,
            SimChange::Resume if was == STANDING_PAUSED => STANDING_RUNNING,
            SimChange::Remove => STANDING_ABSENT,
            SimChange::Pause if was == STANDING_RUNNING => STANDING_PAUSED,
            _ => was,
        };
        match listed {
            _ if now == was => return Ok(was),
            Some(k) if now == STANDING_RUNNING => {
                self.steered.remove(k);
            }
            Some(k) => self.steered[k].1 = now,
            None => self.steered.push((play.clone(), now)),
        }
        let running = (self.root_plays.iter())
            .filter(|play| self.steered.iter().all(|(other, _)| other != *play))
            .cloned()
            .collect::<Vec<_>>();
        self.running = if self.steered.is_empty() {
            None
        } else if running.is_empty() {
            Some(None)
        } else {
            let mut state = game_state::GameState::new(&self.game_config);
            state.board_tiles.copy_from_slice(&self.board_tiles);
            state.turn = self.turn;
            state.players[self.turn as usize]
                .rack
                .clone_from(&self.rack);
            state.bag.set_from_iter([]);
            let mut taken = Taken::<PlayScoreRoom>::from(&self.game_config.play_score_rooms)?;
            Some(Some(
                endgame::RootMoves::checked(
                    &movegen::BoardSnapshot::new(
                        &state.board_tiles,
                        &self.game_config,
                        &movegen::Vocab::bare(self.kwg.kwg()),
                        &self.game_config.no_leaves,
                    ),
                    &state,
                    running,
                    &mut taken.ps,
                )
                .map_err(wolges_err)?,
            ))
        };
        // the answer is searched afresh among the running moves
        self.finished = None;
        let a = &mut self.answer;
        (a.play, a.value, a.exact, a.depth) = (None, None, false, Some(0));
        a.spread = points(equity::Equity::new(self.lead));
        a.line = Some(Vec::new());
        self.order_paused();
        Ok(was)
    }

    // with an empty bag, the paused moves' first-move rows taken from the
    // answer, which they stay in as they were
    fn paused_rows(&mut self) -> Option<Vec<EndgameCandidate>> {
        let old = self.answer.candidates.take()?;
        let paused = (self.steered.iter())
            .filter(|&&(_, standing)| standing == STANDING_PAUSED)
            .map(|(play, _)| kibitzer::JsonPlay::from(play))
            .collect::<Vec<_>>();
        Some(
            old.into_iter()
                .filter(|row| paused.contains(&row.play))
                .collect(),
        )
    }

    // with an empty bag, the first moves listed without the removed ones, the
    // paused ones last
    fn order_paused(&mut self) {
        if self.steered.is_empty() {
            return;
        }
        let Some(listed) = self.answer.candidates.as_mut() else {
            return;
        };
        let standing = |row: &EndgameCandidate| {
            (self.steered.iter())
                .find(|(play, _)| kibitzer::JsonPlay::from(play) == row.play)
                .map(|&(_, standing)| standing)
        };
        listed.retain(|row| standing(row) != Some(STANDING_ABSENT));
        listed.sort_by_key(|row| standing(row).is_some());
    }

    // one solve of at most ms on the clock (none: no limit), on the table
    // earlier steps kept
    fn solve(
        &mut self,
        ms: Option<f64>,
        clock: endgame::Clock,
        memory: fn() -> usize,
        priority: &[movegen::Play],
    ) -> Result<(), String> {
        // the bag orders walked go with the search they were walked on
        self.orders.clear();
        if matches!(self.running, Some(None)) {
            return Ok(());
        }
        let cap = self.cap(memory);
        let vocab = movegen::Vocab::bare(self.kwg.kwg());
        let Some(mut solver) = step_solver!(self, &vocab, cap.clone()) else {
            self.answer.stopped = Some("memory");
            return Ok(());
        };
        match self.table.take() {
            Some(table) => {
                if solver.give_table(table).is_err() {
                    return Err("endgame: its table belongs to other tables".into());
                }
            }
            None if self.reserve != 0 => {
                solver.reserve_table(self.reserve_in(memory));
            }
            None => {}
        }
        let limits = endgame::Limits {
            time: ms.map(|ms| std::time::Duration::from_secs_f64(ms / 1000.0)),
            states: None,
            memory: cap,
            clock: Some(clock),
            stop: None,
        };
        let lead = points(equity::Equity::new(self.lead));
        let steps = self.answer.steps + 1;
        let answer = if let Some(progress) = self.peg_bag.as_mut() {
            let peg = solver.resume_peg_best(progress, &limits, 1, priority);
            let peg = peg
                .map_err(wolges_err)
                .and_then(|peg| peg.map_err(|unsupported| unsupported.to_string()));
            let peg = match peg {
                Ok(peg) => peg,
                Err(e) => {
                    self.table = Some(solver.take_table());
                    self.solver = Some(solver.into_kept());
                    return Err(e);
                }
            };
            // the search's margins are the leads the game ends with; none yet
            // when a limit stopped it before it valued a move, as before a
            // step
            let valued = peg.best_move.is_some();
            let value = valued.then(|| points(peg.expected_margin) - lead);
            let (endgames, nodes) = progress.searched();
            let (k, n) = progress.part_of();
            EndgameAnswer {
                stopped: stopped_by(peg.exact, peg.out_of_memory),
                part: (n > 1).then_some([k, n]),
                out_of_memory_in: None,
                bag: self.bag,
                steps,
                nodes,
                exact: peg.exact,
                play: peg.best_move.as_ref().map(Into::into),
                value,
                spread: lead + value.unwrap_or(0.0),
                depth: Some(peg.depth),
                line: None,
                win: valued.then_some(peg.win_pct),
                // listed from the search as a read asks (listed)
                candidates: Some(Vec::new()),
                endgames: Some(endgames),
                moves: progress.moves().map(|(valued, of)| [valued, of]),
                depth_in_progress: Some(progress.depth_under_way()),
            }
        } else {
            let mut racks = [Vec::new(), Vec::new()];
            racks[self.turn as usize].extend_from_slice(&self.rack);
            racks[1 - self.turn as usize].extend(
                (0u8..)
                    .zip(&self.unseen)
                    .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize)),
            );
            solver.init_after_scoreless_turns(
                &self.board_tiles,
                [&racks[0], &racks[1]],
                self.pass_turns,
                self.zero_turns,
            );
            let root_moves = match &mut self.running {
                Some(running) => running,
                None => &mut self.root_moves,
            };
            let solved = match self.finished {
                Some(finished) => {
                    solver.solve_within_after(self.turn, &limits, finished, root_moves)
                }
                None => solver.solve_within(self.turn, &limits, root_moves),
            };
            let solved = match solved {
                Ok(solved) => solved,
                Err(e) => {
                    self.table = Some(solver.take_table());
                    self.solver = Some(solver.into_kept());
                    return Err(wolges_err(e));
                }
            };
            self.nodes += solver.searched();
            if let Some(value) = solved.value {
                self.finished = Some((solved.depth, value));
            }
            let mut line = Vec::new();
            solver
                .collect_pv(self.turn, &mut line, root_moves)
                .map_err(wolges_err)?;
            let value = solved.value.map(points);
            EndgameAnswer {
                stopped: stopped_by(solved.exact, solved.out_of_memory),
                part: None,
                out_of_memory_in: solved.out_of_memory_in_moves.then_some("moves"),
                bag: 0,
                steps,
                nodes: self.nodes,
                exact: solved.exact,
                play: line.first().map(|(_, play)| play.into()),
                value,
                spread: lead + value.unwrap_or(0.0),
                depth: Some(solved.depth),
                line: Some(
                    (line.iter())
                        .map(|(value, play)| EndgamePly {
                            play: play.into(),
                            value: points(*value),
                        })
                        .collect(),
                ),
                win: None,
                candidates: None,
                endgames: None,
                moves: None,
                depth_in_progress: None,
            }
        };
        self.table = Some(solver.take_table());
        self.solver = Some(solver.into_kept());
        let candidates = if self.keep_first_moves {
            Some(self.answer.candidates.take())
        } else if !self.in_bag && !self.steered.is_empty() {
            Some(self.paused_rows())
        } else {
            None
        };
        self.answer.take(answer, self.in_bag);
        if let Some(candidates) = candidates {
            self.answer.candidates = candidates;
        }
        Ok(())
    }

    // with an empty bag, every first move's value, on the table the steps
    // kept, in at most ms milliseconds, into the answer's candidates: best
    // first, each exact once no line is cut short; one a limit stopped before
    // its first depth is left out
    fn value_first_moves(
        &mut self,
        ms: f64,
        clock: endgame::Clock,
        memory: fn() -> usize,
        priority: &[movegen::Play],
    ) -> Result<(), String> {
        if matches!(self.running, Some(None)) {
            return Ok(());
        }
        let cap = self.cap(memory);
        let vocab = movegen::Vocab::bare(self.kwg.kwg());
        let Some(mut solver) = step_solver!(self, &vocab, cap.clone()) else {
            self.answer.stopped = Some("memory");
            return Ok(());
        };
        match self.table.take() {
            Some(table) => {
                if solver.give_table(table).is_err() {
                    return Err("endgame: its table belongs to other tables".into());
                }
            }
            None if self.reserve != 0 => {
                solver.reserve_table(self.reserve_in(memory));
            }
            None => {}
        }
        let limits = endgame::Limits {
            time: Some(std::time::Duration::from_secs_f64(ms / 1000.0)),
            states: None,
            memory: cap,
            clock: Some(clock),
            stop: None,
        };
        let lead = points(equity::Equity::new(self.lead));
        let mut racks = [Vec::new(), Vec::new()];
        racks[self.turn as usize].extend_from_slice(&self.rack);
        racks[1 - self.turn as usize].extend(
            (0u8..)
                .zip(&self.unseen)
                .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize)),
        );
        solver.init_after_scoreless_turns(
            &self.board_tiles,
            [&racks[0], &racks[1]],
            self.pass_turns,
            self.zero_turns,
        );
        let root_moves = match &mut self.running {
            Some(running) => running,
            None => &mut self.root_moves,
        };
        let valued = solver.value_first_moves(self.turn, &limits, root_moves, priority);
        self.nodes += solver.searched();
        self.table = Some(solver.take_table());
        self.solver = Some(solver.into_kept());
        let valued = valued.map_err(wolges_err)?;
        let candidates = (valued.iter())
            .filter_map(|first| {
                let value = points(first.value?);
                let spread = lead + value;
                Some(EndgameCandidate {
                    play: (&first.play).into(),
                    win: Some(if spread > 0.0 {
                        1.0
                    } else if spread < 0.0 {
                        0.0
                    } else {
                        0.5
                    }),
                    value: Some(value),
                    draws: None,
                    deals: None,
                    won: None,
                    bag_orders: None,
                    bag_orders_won: None,
                    bag_orders_won_adversarial: None,
                    bag_orders_won_cooperative: None,
                    bag_orders_won_adversarial_halves: None,
                    bag_orders_won_cooperative_halves: None,
                    draws_total: None,
                    exact: first.exact,
                    cut: false,
                })
            })
            .collect::<Vec<_>>();
        if self.keep_first_moves {
            let kept = self.answer.candidates.get_or_insert_default();
            // each kept move's place by its play's hash, made once a step
            let hasher = fash::MyHasherDefault::default();
            let mut place_of_hash = fash::MyHashMap::<u64, usize>::default();
            if kept.try_reserve(candidates.len()).is_err()
                || (place_of_hash.try_reserve(kept.len() + candidates.len())).is_err()
            {
                return Err(OUT_OF_MEMORY.into());
            }
            for (at, old) in kept.iter().enumerate() {
                place_of_hash
                    .entry(json_play_hash(&hasher, &old.play))
                    .or_insert(at);
            }
            for candidate in candidates {
                let hash = json_play_hash(&hasher, &candidate.play);
                let at = match place_of_hash.get(&hash) {
                    Some(&at) if kept[at].play == candidate.play => Some(at),
                    // another play has its hash: it is kept if it is found
                    Some(_) => kept.iter().position(|old| old.play == candidate.play),
                    None => None,
                };
                match at {
                    Some(at) if !kept[at].exact || candidate.exact => kept[at] = candidate,
                    None => {
                        place_of_hash.entry(hash).or_insert(kept.len());
                        kept.push(candidate);
                    }
                    _ => {}
                }
            }
            kept.sort_by(|a, b| match (b.value, a.value) {
                (Some(b), Some(a)) => b.total_cmp(&a),
                (b, a) => b.is_some().cmp(&a.is_some()),
            });
        } else {
            let mut candidates = candidates;
            candidates.extend(self.paused_rows().into_iter().flatten());
            self.answer.candidates = Some(candidates);
        }
        self.order_paused();
        Ok(())
    }
}

fn decode_json_play(play: &kibitzer::JsonPlay) -> Result<movegen::Play, String> {
    if let kibitzer::JsonPlay::Play { word, score, .. } = play {
        if word.contains(&i8::MIN) {
            return Err("invalid blank tile".into());
        }
        if score.checked_mul(equity::SCALE).is_none() {
            return Err("score out of range".into());
        }
    }
    Ok(play.into())
}

fn decode_root_plays(
    requested: &[kibitzer::JsonPlay],
    field: &str,
) -> Result<Vec<movegen::Play>, String> {
    let mut plays = Vec::new();
    plays
        .try_reserve_exact(requested.len())
        .map_err(|_| OUT_OF_MEMORY)?;
    for (i, play) in requested.iter().enumerate() {
        plays.push(decode_json_play(play).map_err(|err| format!("{field}[{i}]: {err}"))?);
    }
    Ok(plays)
}

// a refusal of wolges's root move check, naming the field the plays came in
// (wolges names them root_moves)
fn root_moves_refusal(err: wolges::error::BoxAnyError, field: &str) -> String {
    let message = wolges_err(err);
    match message.strip_prefix("root_moves") {
        Some(rest) => format!("{field}{rest}"),
        None => message,
    }
}

// a play's hash by what its JSON holds, equal plays hashing alike
fn json_play_hash(hasher: &fash::MyHasherDefault, play: &kibitzer::JsonPlay) -> u64 {
    use std::hash::BuildHasher;
    match play {
        kibitzer::JsonPlay::Exchange { tiles } => hasher.hash_one((0u8, tiles)),
        kibitzer::JsonPlay::Play {
            down,
            lane,
            idx,
            word,
            score,
        } => hasher.hash_one((1u8, down, lane, idx, word, score)),
    }
}

// a new endgame's handle
#[wasm_bindgen]
pub fn endgame_new(req_str: String) -> Result<u32, JsValue> {
    Ok(do_endgame_new(&req_str, page_memory, page_size)?)
}

fn do_endgame_new(
    req_str: &str,
    memory: fn() -> usize,
    page: fn() -> usize,
) -> Result<u32, String> {
    let req = serde_json::from_str::<EndgameNewRequest>(req_str).map_err(err_to_str)?;
    let kwg = (CACHED_KWG
        .read()
        .map_err(err_to_str)?
        .get(&req.lexicon)
        .cloned())
    .ok_or("missing kwg")?;
    let game_config = (CACHED_GAME_CONFIG
        .read()
        .map_err(err_to_str)?
        .get(&req.rules)
        .cloned())
    .ok_or("missing game_config")?;
    if !kwg.fits_alphabet(game_config.alphabet().len()) {
        return Err(format!(
            "lexicon: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }
    if game_config.num_players() != 2 {
        return Err("endgame: the rules are not for two players".into());
    }
    let rack_size = game_config.rack_size() as usize;
    if req.rack.is_empty() {
        return Err("endgame: the rack is empty".into());
    }
    if req.rack.len() > rack_size {
        return Err(format!(
            "rack: max {rack_size} tiles, found {} tiles",
            req.rack.len()
        ));
    }
    let turn = req.turn as usize;
    if turn >= 2 {
        return Err(format!("turn: must be >= 0 and < 2, found {turn}"));
    }
    if req.scores.len() != 2 {
        return Err(format!(
            "scores: length must be 2, found {}",
            req.scores.len()
        ));
    }
    // a request's scores are points; the game keeps millipoints
    let scores = (req.scores.iter())
        .map(|&points| points.checked_mul(equity::SCALE))
        .collect::<Option<Vec<_>>>()
        .and_then(|scores| scores[turn].checked_sub(scores[1 - turn]))
        .ok_or_else(|| {
            format!(
                "scores: each must be within {} points, and their difference too, found [{}]",
                i32::MAX / equity::SCALE,
                error::Joined(&req.scores, ", ")
            )
        })?;
    // a cap past what the page can have is never reached
    // the cap in bytes, as many as a usize holds at most (on wasm32, 4096 MiB
    // shifted would wrap to none)
    let max_memory = req.max_memory_mb.map(|mb| mb.saturating_mul(1 << 20));
    let limit = max_memory.map(|bytes| endgame::MemoryLimit {
        bytes: cap_bytes(bytes, page()),
        held: memory,
        reserved: Some(&RESERVED),
    });

    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &req.rack, &req.board_tiles)
        .map_err(wolges_err)?;
    let shortlist = shortlist::attach(
        req.shortlist,
        &req.rules,
        &kwg,
        &kibitzer.board_tiles,
        &req.rack,
    )?;
    if req.root_moves.is_some() && req.root_ids.is_some() {
        return Err("give root_moves or root_ids, not both".into());
    }
    // the tiles the side to move cannot see: the other side's rack, and the
    // bag's, if any
    let unseen = kibitzer.available_tally.clone();
    let num_unseen = unseen.iter().map(|&count| count as usize).sum::<usize>();
    // the other side holding no tiles went out, so the game is over
    if num_unseen == 0 {
        return Err("endgame: the other side holds no tiles, so the game is over".into());
    }
    let bag = num_unseen.saturating_sub(rack_size);
    let in_bag = bag != 0;
    if in_bag && req.rack.len() != rack_size && req.mover_unknown == 0 {
        return Err("endgame: with a tile in the bag the rack must be full".into());
    }
    // with two tiles or more in the bag, what each player knows and the
    // exchanges made are the position's too
    let committed_exchange = bag == 1 && game_config.exchange_tile_limit() <= 1;
    let bag_options = req.estimates || req.cuts.is_some() || req.part.is_some();
    let bag_search = if in_bag {
        let fields_required = bag >= 2 || committed_exchange || bag_options;
        let model = match req.model.as_deref() {
            Some("info_sets") => endgame::PegModel::InfoSets,
            Some("determinized") => endgame::PegModel::Determinized,
            Some("random_draws") => endgame::PegModel::RandomDraws,
            Some("adversarial") => endgame::PegModel::Adversarial,
            Some("cooperative") => endgame::PegModel::Cooperative,
            found => {
                let quoted;
                let found: &dyn std::fmt::Display = match found {
                    Some(found) => {
                        quoted = error::Quoted(found);
                        &quoted
                    }
                    None => &"none",
                };
                return Err(format!(
                    "model: \"info_sets\", \"determinized\", \"random_draws\", \"adversarial\", or \"cooperative\" with {bag} tiles in the bag, found {found}"
                ));
            }
        };
        let exchanges = match req.exchanges {
            Some(made) => made,
            None if !fields_required => [0, 0],
            None => {
                return Err(format!(
                    "exchanges: each player's, with {bag} tiles in the bag"
                ));
            }
        };
        if exchanges.iter().any(|&made| made < 0) {
            return Err(format!(
                "exchanges: each must be >= 0, found [{}]",
                error::Joined(&exchanges, ", ")
            ));
        }
        // the opponent's rack is full with a tile in the bag
        check_known("known", &req.known, rack_size, &unseen)?;
        Some((model, exchanges))
    } else {
        None
    };
    let mut rack = req.rack;
    rack.sort_unstable();
    let root_field = if req.root_ids.is_some() {
        "root_ids"
    } else {
        "root_moves"
    };
    let root_plays = match (req.root_moves, req.root_ids) {
        (Some(requested), None) => Some(decode_root_plays(&requested, "root_moves")?),
        (None, Some(ids)) => Some(shortlist::copy_plays(
            shortlist::attached(&shortlist)?,
            &ids,
        )?),
        (None, None) => None,
        (Some(_), Some(_)) => unreachable!("root lists already checked"),
    };
    let mut root_moves = if let Some(plays) = root_plays {
        let mut state = game_state::GameState::new(&game_config);
        state.board_tiles.copy_from_slice(&kibitzer.board_tiles);
        state.turn = req.turn;
        state.players[turn].rack.clone_from(&rack);
        state.players[turn].num_exchanges = bag_search.as_ref().map_or(0, |(_, made)| made[turn]);
        state.bag.set_from_iter(std::iter::repeat_n(0, bag));
        let mut taken = Taken::<PlayScoreRoom>::from(&game_config.play_score_rooms)?;
        Some(
            endgame::RootMoves::checked(
                &movegen::BoardSnapshot::new(
                    &state.board_tiles,
                    &game_config,
                    &movegen::Vocab::bare(&kwg.kwg),
                    &game_config.no_leaves,
                ),
                &state,
                plays,
                &mut taken.ps,
            )
            .map_err(|err| root_moves_refusal(err, root_field))?,
        )
    } else {
        None
    };
    let peg_bag = match bag_search {
        Some((model, exchanges)) => {
            // the position's splits, taken only where the cap has room for
            // them
            let progress = endgame::PegBagProgress::new_within(
                &game_config,
                endgame::PegBagPosition {
                    mover: req.turn,
                    board: kibitzer.board_tiles.clone(),
                    mover_rack: rack.clone(),
                    unseen_tally: unseen.clone(),
                    bag_size: bag,
                    score_diff: equity::Equity::new(scores),
                    scoreless: [req.pass_turns, req.zero_turns],
                    exchanges,
                    model,
                    opponent_known: req.known,
                },
                endgame::PegBagChoices {
                    part: req.part.map_or((0, 1), |[k, n]| (k, n)),
                    estimates: req.estimates,
                    cuts: req.cuts != Some(false),
                    mover_unknown: req.mover_unknown,
                    roots: match root_moves.take() {
                        Some(root_moves) => endgame::PegBagRoots::Only(root_moves),
                        None => endgame::PegBagRoots::Every,
                    },
                },
                limit.as_ref(),
            )
            .map_err(wolges_err)?
            .ok_or(OUT_OF_MEMORY)?;
            Some(progress)
        }
        None => None,
    };
    // an endgame warmed by one before it (warm_from), of the same rules and
    // lexicon: the new one takes that one's table, which then leaves that one,
    // whose later steps start cold, and is given over to a graph pruned anew
    // from the lexicon's own, never that one's: a phoney left on the board
    // since lets a valid move make a word that one's prune dropped. The
    // bag may hold tiles in either, as a search with tiles in the bag keeps
    // what its endgames learn in the same table. Taken last, so a request
    // refused leaves the table where it was
    let warm = match req.warm_from {
        None => None,
        Some(from) => {
            let endgames = ENDGAMES.lock().map_err(err_to_str)?;
            let source = endgames
                .live
                .get(&from)
                .ok_or_else(|| format!("warm_from: {}", no_endgame(from)))?;
            if source.rules != req.rules || source.lexicon != req.lexicon {
                return Err(format!(
                    "warm_from: endgame {from} has other rules or another lexicon"
                ));
            }
            // the source's own game_config too: a table goes only to a solver
            // of the very tables it was made with
            Some((from, std::sync::Arc::clone(&source.game_config)))
        }
    };
    // a graph pruned here, with its run letters; under a cap, pruned within
    // it, and where it has not room for the prune the lexicon's own graph,
    // whatever the prune took let go (the prune is for speed alone)
    let pruned = |game_config: &CachedRules| -> Result<_, String> {
        // a graph pruned already is taken with its run letters, where they fit
        if req.pruned {
            let bits = kwg
                .kwg
                .run_bits_if(|bytes| limit.as_ref().is_none_or(|memory| memory.has_room(bytes)));
            return Ok(std::sync::Arc::new(EndgameGraph::Lexicon(
                std::sync::Arc::clone(&kwg),
                bits,
            )));
        }
        let Some(memory) = &limit else {
            let pruned = pruned_kwg(game_config, &kibitzer.board_tiles, &kwg)?;
            return Ok(std::sync::Arc::new(EndgameGraph::Pruned(
                kwg::RunGraph::new(pruned),
            )));
        };
        let pruned = pruned_kwg_within(game_config, &kibitzer.board_tiles, &kwg, memory)?;
        Ok(std::sync::Arc::new(match pruned {
            Some(pruned) => EndgameGraph::Pruned(pruned),
            None => EndgameGraph::of_lexicon(std::sync::Arc::clone(&kwg)),
        }))
    };
    let (game_config, kwg, table) = match warm {
        Some((from, game_config)) => {
            let kwg = pruned(&game_config)?;
            let table = (ENDGAMES.lock().map_err(err_to_str)?.live.get_mut(&from))
                .ok_or_else(|| format!("warm_from: {}", no_endgame(from)))?
                .table
                .take()
                .map(|table| table.for_another_graph(&movegen::Vocab::bare(kwg.kwg())));
            (game_config, kwg, table)
        }
        None => (
            std::sync::Arc::clone(&game_config),
            pruned(&game_config)?,
            None,
        ),
    };
    let reserve = (req.reserve_mb.unwrap_or(0).saturating_mul(1 << 20))
        .min(max_memory.map_or(usize::MAX, |bytes| cap_bytes(bytes, page()) / 2));
    let endgame = Endgame {
        shortlist,
        priority: None,
        game_config,
        kwg,
        lexicon: req.lexicon,
        rules: req.rules,
        board_tiles: kibitzer.board_tiles.clone(),
        rack,
        unseen,
        in_bag,
        bag,
        peg_bag,
        root_moves,
        root_plays: Vec::new(),
        steered: Vec::new(),
        running: None,
        keep_first_moves: false,
        turn: req.turn,
        lead: scores,
        scores: [req.scores[0], req.scores[1]],
        pass_turns: req.pass_turns,
        zero_turns: req.zero_turns,
        max_memory,
        page,
        reserve,
        table,
        solver: None,
        finished: None,
        nodes: 0,
        orders: Vec::new(),
        answer: EndgameAnswer {
            stopped: None,
            part: req.part.filter(|&[_, n]| n > 1),
            out_of_memory_in: None,
            bag,
            steps: 0,
            nodes: 0,
            exact: false,
            play: None,
            value: None,
            spread: points(equity::Equity::new(scores)),
            depth: Some(0),
            line: (!in_bag).then(Vec::new),
            win: None,
            candidates: in_bag.then(Vec::new),
            endgames: in_bag.then_some(0),
            moves: None,
            depth_in_progress: in_bag.then_some(None),
        },
    };

    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    let handle = endgames
        .made
        .checked_add(1)
        .ok_or("too many endgames made")?;
    endgames.made = handle;
    endgames.live.insert(handle, endgame);
    Ok(handle)
}

// order pending first plays for subsequent steps. An empty array clears it.
#[wasm_bindgen]
pub fn endgame_prioritize(handle: u32, ids: &[u32]) -> Result<(), JsValue> {
    Ok(do_endgame_prioritize(handle, ids)?)
}

fn do_endgame_prioritize(handle: u32, ids: &[u32]) -> Result<(), String> {
    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    let endgame = endgames
        .live
        .get_mut(&handle)
        .ok_or_else(|| no_endgame(handle))?;
    if ids.is_empty() {
        endgame.priority = None;
    } else {
        let shortlist = shortlist::attached(&endgame.shortlist)?;
        endgame.priority = Some(shortlist::copy_plays(shortlist, ids)?.into());
        if endgame.bag == 0 {
            endgame.keep_first_moves = true;
        }
    }
    Ok(())
}

fn endgame_change(
    handle: u32,
    plays: &[movegen::Play],
    change: SimChange,
) -> Result<Vec<u8>, String> {
    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    let endgame = endgames
        .live
        .get_mut(&handle)
        .ok_or_else(|| no_endgame(handle))?;
    let peg_change = || match change {
        SimChange::Add => endgame::PegBagChange::Add,
        SimChange::Remove => endgame::PegBagChange::Remove,
        SimChange::Pause => endgame::PegBagChange::Pause,
        SimChange::Resume => endgame::PegBagChange::Resume,
    };
    let standing = |was| match was {
        endgame::PegBagStanding::Absent => STANDING_ABSENT,
        endgame::PegBagStanding::Running => STANDING_RUNNING,
        endgame::PegBagStanding::Paused => STANDING_PAUSED,
    };
    let mut before = Vec::new();
    before
        .try_reserve_exact(plays.len())
        .map_err(|_| OUT_OF_MEMORY)?;
    for play in plays {
        let was = if let Some(progress) = endgame.peg_bag.as_mut() {
            standing(progress.change(play, peg_change()))
        } else {
            endgame.change_root(play, &change, page_memory)?
        };
        before.push(was);
    }
    if !plays.is_empty() {
        endgame.answer.exact = false;
    }
    Ok(before)
}

#[derive(serde::Serialize)]
struct EndgameChanged {
    play: kibitzer::JsonPlay,
    was: &'static str,
}

fn do_endgame_change(handle: u32, plays_str: &str, change: SimChange) -> Result<String, String> {
    let requested =
        serde_json::from_str::<Vec<kibitzer::JsonPlay>>(plays_str).map_err(err_to_str)?;
    let plays = decode_root_plays(&requested, "plays")?;
    let before = endgame_change(handle, &plays, change)?;
    let answer = (plays.iter().zip(before))
        .map(|(play, was)| EndgameChanged {
            play: play.into(),
            was: ["absent", "running", "paused"][was as usize],
        })
        .collect::<Vec<_>>();
    serde_json::to_string(&answer).map_err(err_to_str)
}

fn do_endgame_change_ids(handle: u32, ids: &[u32], change: SimChange) -> Result<Vec<u8>, String> {
    let plays = {
        let endgames = ENDGAMES.lock().map_err(err_to_str)?;
        let endgame = endgames
            .live
            .get(&handle)
            .ok_or_else(|| no_endgame(handle))?;
        shortlist::copy_plays(shortlist::attached(&endgame.shortlist)?, ids)?
    };
    endgame_change(handle, &plays, change)
}

#[wasm_bindgen]
pub fn endgame_add(handle: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_change(handle, &plays_str, SimChange::Add)?)
}

#[wasm_bindgen]
pub fn endgame_remove(handle: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_change(handle, &plays_str, SimChange::Remove)?)
}

#[wasm_bindgen]
pub fn endgame_pause(handle: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_change(handle, &plays_str, SimChange::Pause)?)
}

#[wasm_bindgen]
pub fn endgame_resume(handle: u32, plays_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_change(handle, &plays_str, SimChange::Resume)?)
}

#[wasm_bindgen]
pub fn endgame_add_ids(handle: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_endgame_change_ids(handle, ids, SimChange::Add)?)
}

#[wasm_bindgen]
pub fn endgame_remove_ids(handle: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_endgame_change_ids(handle, ids, SimChange::Remove)?)
}

#[wasm_bindgen]
pub fn endgame_pause_ids(handle: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_endgame_change_ids(handle, ids, SimChange::Pause)?)
}

#[wasm_bindgen]
pub fn endgame_resume_ids(handle: u32, ids: &[u32]) -> Result<Vec<u8>, JsValue> {
    Ok(do_endgame_change_ids(handle, ids, SimChange::Resume)?)
}

// a step of an endgame, as EndgameAnswer
#[wasm_bindgen]
pub fn endgame_step(handle: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_step(handle, &req_str, page_clock, page_memory)?)
}

fn do_endgame_step(
    handle: u32,
    req_str: &str,
    clock: endgame::Clock,
    memory: fn() -> usize,
) -> Result<String, String> {
    let req = serde_json::from_str::<EndgameStepRequest>(req_str).map_err(err_to_str)?;
    let ms = match req.ms {
        Some(ms) if ms >= 0.0 && ms.is_finite() => Some(ms),
        Some(ms) => return Err(format!("ms: {ms} is not a time to run")),
        None => None,
    };
    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    let endgame = endgames
        .live
        .get_mut(&handle)
        .ok_or_else(|| no_endgame(handle))?;
    if let Some(ms) = req.first_moves_ms {
        if !(ms >= 0.0 && ms.is_finite()) {
            return Err(format!("first_moves_ms: {ms} is not a time to run"));
        }
        if endgame.bag != 0 {
            return Err(
                "first_moves_ms: with tiles in the bag every move is valued in candidates".into(),
            );
        }
    }
    // the answer asked for, checked before the step's solve, so that a step
    // refused for it changes nothing
    if req.draws_of.is_none() && req.draws_range.is_some() {
        return Err("draws_range: it pages draws_of's rows, so give draws_of".into());
    }
    if req.draws_of.is_none() && req.drawn_range.is_some() {
        return Err("drawn_range: it pages draws_of's drawn rows, so give draws_of".into());
    }
    let draws_of = (req.draws_of)
        .map(|draws_of| endgame.draws_named(draws_of))
        .transpose()?;
    let inline = (req.priority.as_ref())
        .map(|plays| decode_root_plays(plays, "priority"))
        .transpose()?;
    if inline.as_ref().is_some_and(|plays| !plays.is_empty()) && endgame.bag == 0 {
        endgame.keep_first_moves = true;
    }
    let kept = endgame.priority.clone();
    let priority = inline.as_deref().or(kept.as_deref()).unwrap_or(&[]);
    // an exact answer stays: no solve can better it
    if ms.is_none_or(|ms| ms > 0.0) && !endgame.answer.exact {
        endgame.solve(ms, clock, memory, priority)?;
    }
    if let Some(ms) = req.first_moves_ms {
        endgame.value_first_moves(ms, clock, memory, priority)?;
    }
    let no_draws = endgame.peg_bag.is_none();
    if req.brief && (draws_of.is_none() || no_draws) && req.candidates_range.is_none() {
        let a = &endgame.answer;
        let brief = EndgameBrief {
            bag: a.bag,
            steps: a.steps,
            nodes: a.nodes,
            exact: a.exact,
            play: &a.play,
            value: a.value,
            spread: a.spread,
            depth: a.depth,
            win: a.win,
            endgames: a.endgames,
            moves: a.moves,
            depth_in_progress: a.depth_in_progress,
            part: a.part,
            out_of_memory_in: a.out_of_memory_in,
            stopped: a.stopped,
        };
        return serde_json::to_string(&brief).map_err(err_to_str);
    }
    let Some(draws_of) = draws_of else {
        if let Some(range) = req.candidates_range {
            return endgame.answer_page(range, None);
        }
        return endgame.answer_json(None);
    };
    if no_draws {
        return match req.candidates_range {
            Some(range) => endgame.answer_page(range, None),
            None => endgame.answer_json(None),
        };
    }
    let i = endgame.place_of(draws_of)?;
    let listed = endgame.peg_bag.as_ref().map(|progress| {
        let total = progress.answer_total();
        (progress.answer_moves(i..i.saturating_add(1)).pop(), total)
    });
    let Some((Some(valued), _)) = listed else {
        return Err(format!(
            "draws_of: {i} is no candidate of the {} with draws",
            listed.map_or(0, |(_, total)| total)
        ));
    };
    let play = valued.play.clone();
    let lead = points(equity::Equity::new(endgame.lead));
    let total = endgame.peg_bag.as_ref().map_or(0, |p| p.splits().0);
    let [from, to] = req
        .draws_range
        .unwrap_or([0, total])
        .map(|at| at.min(total));
    let to = to.max(from);
    let rows = match endgame.draws(&play, from..to, clock, memory)? {
        Ok(rows) => rows,
        Err(endgame::PegBagRowsMissing::Stopped {
            out_of_memory: true,
        }) => {
            // the cap stopped the rows: the answer as it is, saying so
            let a = &mut endgame.answer;
            let (was, was_in) = (a.stopped, a.out_of_memory_in);
            (a.stopped, a.out_of_memory_in) = (Some("memory"), Some("draws"));
            let answer = match req.candidates_range {
                Some(range) => endgame.answer_page(range, None),
                None => endgame.answer_json(None),
            };
            let a = &mut endgame.answer;
            (a.stopped, a.out_of_memory_in) = (was, was_in);
            return answer;
        }
        Err(missing) => return Err(format!("draws_of: no rows, {missing}")),
    };
    let draws = bag_draws(rows, lead, req.drawn_range);
    if let Some(range) = req.candidates_range {
        return endgame.answer_page(range, Some((i, draws, total)));
    }
    endgame.answer_json(Some((i, draws, total)))
}

// endgame_line: a play and one order of the bag's tiles, as drawn, and at most
// this many milliseconds (none: no limit)
#[derive(serde::Deserialize)]
struct EndgameLineRequest {
    play: kibitzer::JsonPlay,
    order: Vec<u8>,
    #[serde(deserialize_with = "nullable")]
    ms: Option<f64>,
}

// a ply of endgame_line's line: the player that makes it and the play
#[derive(serde::Serialize)]
struct EndgameLinePly {
    player: u8,
    play: kibitzer::JsonPlay,
}

// endgame_line's line, each ply as EndgameLinePly, written from the line found
struct EndgameLineJson<'a>(&'a [(u8, movegen::Play)]);

impl serde::Serialize for EndgameLineJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|(player, play)| EndgameLinePly {
            player: *player,
            play: play.into(),
        }))
    }
}

// endgame_line's answer: the line, each player's score at the game's end, in
// points, and the mover's outcome ("win", "draw", or "loss"), each none where
// a limit stopped it; and what did, as EndgameAnswer's
#[derive(serde::Serialize)]
struct EndgameLineAnswer<'a> {
    line: Option<EndgameLineJson<'a>>,
    scores: Option<[f64; 2]>,
    outcome: Option<&'static str>,
    stopped: Option<&'static str>,
}

// a play's line to the game's end for one order of the bag, as
// EndgameLineAnswer
#[wasm_bindgen]
pub fn endgame_line(handle: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_line(handle, &req_str, page_clock, page_memory)?)
}

fn do_endgame_line(
    handle: u32,
    req_str: &str,
    clock: endgame::Clock,
    memory: fn() -> usize,
) -> Result<String, String> {
    let req = serde_json::from_str::<EndgameLineRequest>(req_str).map_err(err_to_str)?;
    let ms = match req.ms {
        Some(ms) if ms >= 0.0 && ms.is_finite() => Some(ms),
        Some(ms) => return Err(format!("ms: {ms} is not a time to run")),
        None => None,
    };
    let play = decode_json_play(&req.play).map_err(|e| format!("play: {e}"))?;
    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    let endgame = endgames
        .live
        .get_mut(&handle)
        .ok_or_else(|| no_endgame(handle))?;
    let (line, out_of_memory) = endgame.line(&play, &req.order, (ms, clock), memory)?;
    let scores = |line: &endgame::PegLine| {
        [0, 1].map(|player| f64::from(endgame.scores[player]) + points(line.gained[player]))
    };
    let answer = EndgameLineAnswer {
        line: line.as_ref().map(|line| EndgameLineJson(&line.plays)),
        scores: line.as_ref().map(scores),
        outcome: line.as_ref().map(|line| match line.outcome {
            std::cmp::Ordering::Greater => "win",
            std::cmp::Ordering::Equal => "draw",
            std::cmp::Ordering::Less => "loss",
        }),
        stopped: stopped_by(line.is_some(), out_of_memory),
    };
    serde_json::to_string(&answer).map_err(err_to_str)
}

// the tiles a play plays: a placement's on the board, an exchange's thrown
// back, none for a pass
fn tiles_played(play: &movegen::Play) -> usize {
    match play {
        movegen::Play::Place { word, .. } => word.iter().filter(|&&tile| tile != 0).count(),
        movegen::Play::Exchange { tiles } => tiles.len(),
    }
}

// endgame_bag_orders's request, read by hand: plays, by their places in the
// last answer's candidates; from, the first grouped bag order of the page; and
// count, how many of them (null: to the end). A field missing or of another
// type is refused as serde_json refuses one, at the request's end
fn bag_orders_request(req_str: &str) -> Result<BagOrdersAsked, String> {
    let req = serde_json::from_str::<serde_json::Value>(req_str).map_err(err_to_str)?;
    // where serde_json points: the request's last character
    let end = req_str.trim_end();
    let line = end.matches('\n').count() + 1;
    let column = end.len() - end.rfind('\n').map_or(0, |at| at + 1);
    let refused = |message: String| format!("{message} at line {line} column {column}");
    let field =
        |name: &str| (req.get(name)).ok_or_else(|| refused(format!("missing field `{name}`")));
    let read = |e: serde_json::Error| refused(e.to_string());
    let plays = serde_json::from_value::<Vec<usize>>(field("plays")?.clone()).map_err(read)?;
    let from = serde_json::from_value::<usize>(field("from")?.clone()).map_err(read)?;
    let count = serde_json::from_value::<Option<usize>>(field("count")?.clone()).map_err(read)?;
    let ms = match serde_json::from_value::<Option<f64>>(field("ms")?.clone()).map_err(read)? {
        Some(ms) if ms >= 0.0 && ms.is_finite() => Some(ms),
        Some(ms) => return Err(format!("ms: {ms} is not a time to run")),
        None => None,
    };
    Ok((plays, from, count, ms))
}

// an endgame_bag_orders request: the plays' places, the page's first order and
// how many, and the most milliseconds to walk (none: no limit)
type BagOrdersAsked = (Vec<usize>, usize, Option<usize>, Option<f64>);

// which bag orders each play asked wins: classes, one for each count of tiles
// played among the plays asked (tiles, total, and the page asked of its
// grouped orders, each its groups and the told-apart orders it stands for),
// and plays (index, tiles, and over the page, results and margins; under a
// reply model, both walked at once, each model's too)
#[wasm_bindgen]
pub fn endgame_bag_orders(handle: u32, req_str: String) -> Result<String, JsValue> {
    Ok(do_endgame_bag_orders(
        handle,
        &req_str,
        page_clock,
        page_memory,
    )?)
}

fn do_endgame_bag_orders(
    handle: u32,
    req_str: &str,
    clock: endgame::Clock,
    memory: fn() -> usize,
) -> Result<String, String> {
    let (plays, from, count, ms) = bag_orders_request(req_str)?;
    let started = clock();
    let mut stopped = false;
    let mut out_of_memory = false;
    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    let endgame = endgames
        .live
        .get_mut(&handle)
        .ok_or_else(|| no_endgame(handle))?;
    if endgame.peg_bag.is_none() {
        return Err("endgame_bag_orders: only with tiles in the bag".into());
    }
    // the answer's two lists, written as they are made, in the frozen order of
    // their fields
    let (mut classes, mut played) = (String::new(), String::new());
    let mut listed = Vec::new();
    for &index in &plays {
        let play = (endgame.candidate(index))
            .ok_or_else(|| format!("plays: no candidate {index} in the last answer"))?;
        let tiles = tiles_played(&play);
        let Some(progress) = endgame.peg_bag.as_mut() else {
            return Err("endgame_bag_orders: only with tiles in the bag".into());
        };
        let class = progress.draw_class(&play);
        let total = progress.class_count(class);
        let from = from.min(total);
        let to = count.map_or(total, |count| from.saturating_add(count).min(total));
        if !listed.contains(&tiles) {
            listed.push(tiles);
            if !classes.is_empty() {
                classes.push(',');
            }
            classes.push_str(&format!(r#"{{"tiles":{tiles},"total":{total},"orders":["#));
            let mut first_order = true;
            progress.class_orders(class, from, |at, first, rest, told, deals| {
                if at >= to {
                    return false;
                }
                if !first_order {
                    classes.push(',');
                }
                first_order = false;
                classes.push_str(r#"{"groups":["#);
                let mut groups = 0;
                let mut group = |tiles: &[u8]| {
                    if groups > 0 {
                        classes.push(',');
                    }
                    groups += 1;
                    classes.push('[');
                    for (i, tile) in tiles.iter().enumerate() {
                        if i > 0 {
                            classes.push(',');
                        }
                        classes.push_str(&tile.to_string());
                    }
                    classes.push(']');
                };
                if !first.is_empty() {
                    group(first);
                }
                for tile in rest {
                    group(std::slice::from_ref(tile));
                }
                let count = endgame::BigInt::product(deals, told.into());
                classes.push_str(&format!(r#"],"count":{count}}}"#));
                true
            });
            classes.push_str("]}");
        }
        // the time asked less what the plays before took, the walk stopped
        // once it is spent
        let spent = clock().saturating_sub(started);
        let time =
            ms.map(|ms| std::time::Duration::from_secs_f64(ms / 1000.0).saturating_sub(spent));
        let (kept, stop) = endgame.bag_orders(&play, from..to, clock, memory, time)?;
        if let Some(by_cap) = stop {
            stopped = true;
            out_of_memory |= by_cap;
        }
        // none kept: the cap refused the walk room, every order unwalked
        let results = kept.map(|kept| &endgame.orders[kept]);
        if !played.is_empty() {
            played.push(',');
        }
        played.push_str(&format!(r#"{{"index":{index},"tiles":{tiles},"#));
        let all = results.map(|results| (&results.outcomes[..], &results.leads[..]));
        push_bag_results(&mut played, "", all, from..to)?;
        // under a reply model, each model's results and margins too
        let progress = endgame.peg_bag.as_ref();
        if progress.is_some_and(|progress| progress.walks_both_replies()) {
            let models = results.map(|results| [&results.adversarial, &results.cooperative]);
            for (i, name) in ["adversarial", "cooperative"].into_iter().enumerate() {
                let all = models.map(|models| (&models[i].outcomes[..], &models[i].leads[..]));
                played.push(',');
                push_bag_results(&mut played, name, all, from..to)?;
            }
        }
        played.push('}');
    }
    let stopped =
        serde_json::to_string(&stopped_by(!stopped, out_of_memory)).map_err(err_to_str)?;
    Ok(format!(
        r#"{{"classes":[{classes}],"plays":[{played}],"stopped":{stopped}}}"#
    ))
}

// a play's results and margins over the orders at, as endgame_bag_orders
// writes them (named for a reply model: results_<name>, margins_<name>), each
// order "?" with margin 0 where none are kept
fn push_bag_results(
    played: &mut String,
    name: &str,
    all: Option<(&[u8], &[i32])>,
    at: std::ops::Range<usize>,
) -> Result<(), String> {
    let suffix = if name.is_empty() { "" } else { "_" };
    played.push_str(r#""results"#);
    played.push_str(suffix);
    played.push_str(name);
    played.push_str(r#"":""#);
    for i in at.clone() {
        played.push(all.map_or('?', |(outcomes, _)| outcomes[i] as char));
    }
    played.push_str(r#"","margins"#);
    played.push_str(suffix);
    played.push_str(name);
    played.push_str(r#"":["#);
    for i in at.clone() {
        if i > at.start {
            played.push(',');
        }
        let lead = all.map_or(0, |(_, leads)| leads[i]);
        let margin = points(equity::Equity::new(lead));
        played.push_str(&serde_json::to_string(&margin).map_err(err_to_str)?);
    }
    played.push(']');
    Ok(())
}

// an endgame let go, with its table and the tables it holds
#[wasm_bindgen]
pub fn endgame_free(handle: u32) -> Result<(), JsValue> {
    Ok(do_endgame_free(handle)?)
}

fn do_endgame_free(handle: u32) -> Result<(), String> {
    let mut endgames = ENDGAMES.lock().map_err(err_to_str)?;
    endgames
        .live
        .remove(&handle)
        .map(|_| ())
        .ok_or_else(|| no_endgame(handle))
}

// a lexicon's graph pruned for a sim, with the rules and the board it was
// pruned for
struct HeldLateKwg {
    rules: String,
    board_tiles: Box<[u8]>,
    kwg: std::sync::Arc<CachedKwg>,
}

// the graph each lexicon was last pruned to for a sim. The lexicon loaded
// again or evicted takes its graph along
static CACHED_LATE_KWG: std::sync::LazyLock<WasmCache<HeldLateKwg>> =
    std::sync::LazyLock::new(Default::default);

fn forget_late_kwg(lexicon: &str) -> Result<(), String> {
    CACHED_LATE_KWG.write().map_err(err_to_str)?.remove(lexicon);
    Ok(())
}

// the lexicon's graph pruned for the board: the one held when it was pruned
// for these rules and this very board, else pruned anew from the lexicon's own
// and held in its place (as wolges's sims keep theirs). A board with tiles
// added is pruned anew too: the tiles may be a phoney left standing, beside
// which a valid move makes a word the graph held dropped
fn late_kwg(
    lexicon: &str,
    rules: &str,
    game_config: &CachedRules,
    board_tiles: &[u8],
    kwg: &CachedKwg,
) -> Result<std::sync::Arc<CachedKwg>, String> {
    let mut cached = CACHED_LATE_KWG.write().map_err(err_to_str)?;
    if let Some(held) = cached.get(lexicon)
        && held.rules == rules
        && held.board_tiles[..] == board_tiles[..]
    {
        return Ok(held.kwg.clone());
    }
    // the graph held is pruned again in place when nothing else holds it
    if let Some(held) = cached.get_mut(lexicon).and_then(std::sync::Arc::get_mut)
        && let Some(pruned) = std::sync::Arc::get_mut(&mut held.kwg)
        && let Some(nodes) = std::sync::Arc::get_mut(&mut pruned.kwg)
    {
        if let Err(e) = prune_into(game_config, board_tiles, kwg, nodes) {
            cached.remove(lexicon);
            return Err(e);
        }
        pruned.max_tile = pruned.kwg.0.iter().map(kwg::Node::tile).max();
        held.rules.clear();
        held.rules.push_str(rules);
        if held.board_tiles.len() == board_tiles.len() {
            held.board_tiles.copy_from_slice(board_tiles);
        } else {
            held.board_tiles = board_tiles.into();
        }
        return Ok(held.kwg.clone());
    }
    // else the graph held goes before the next is made, never two at once
    cached.remove(lexicon);
    let pruned = std::sync::Arc::new(CachedKwg::new(pruned_kwg(game_config, board_tiles, kwg)?));
    cached.insert(
        lexicon.into(),
        HeldLateKwg {
            rules: rules.into(),
            board_tiles: board_tiles.into(),
            kwg: pruned.clone(),
        }
        .into(),
    );
    Ok(pruned)
}

// the lexicon's words the board can still take, whatever the racks, made into
// a graph of their own, as wolges's endgame command prunes its own: the same
// answers, a far smaller graph to generate on. It is made in the nodes the
// lexicon's pruner was last given, if any
fn pruned_kwg(
    game_config: &CachedRules,
    board_tiles: &[u8],
    lexicon: &CachedKwg,
) -> Result<Kwg, String> {
    let mut graph = kwg::Kwg(Vec::new());
    prune_into(game_config, board_tiles, lexicon, &mut graph)?;
    Ok(graph)
}

// pruned_kwg's graph with its run letters, each growth of the prune, the
// build, the graph, and the run letters taken only within memory: none where
// it has not room for the prune or the graph, and no run letters where it has
// not room for them (whatever it took let go). Nothing of the prune is kept
// past it
fn pruned_kwg_within(
    game_config: &CachedRules,
    board_tiles: &[u8],
    lexicon: &CachedKwg,
    memory: &endgame::MemoryLimit,
) -> Result<Option<kwg::RunGraph<kwg::Node24>>, String> {
    Ok(
        pruned_graph_within(game_config, board_tiles, lexicon, memory)?
            .map(|graph| kwg::RunGraph::new_if(graph, |bytes| memory.has_room(bytes))),
    )
}

// pruned_kwg_within's graph, with no run letters
fn pruned_graph_within(
    game_config: &CachedRules,
    board_tiles: &[u8],
    lexicon: &CachedKwg,
    memory: &endgame::MemoryLimit,
) -> Result<Option<Kwg>, String> {
    let empty_klv = Klv::empty().map_err(wolges_err)?;
    let mut words = Vec::<bites::Bites>::new();
    let mut refused = false;
    let pruned = game_config.lend()?.gen_remaining_words_within(
        &movegen::BoardSnapshot::new(
            board_tiles,
            game_config,
            &movegen::Vocab::bare(&lexicon.kwg),
            &empty_klv,
        ),
        Some(memory),
        |word: &[u8]| {
            // a word too long to be held in its Bites takes its tiles' bytes
            // too
            refused = refused
                || endgame::room_in(Some(memory), &mut words, 1).is_err()
                || (word.len() >= std::mem::size_of::<bites::Bites>()
                    && !memory.has_room(word.len()));
            if !refused {
                words.push(word.into());
            }
        },
    );
    if pruned.is_err() || refused {
        return Ok(None);
    }
    let mut builder = build::Builder::default();
    let bytes = match builder.build_for_game_within(game_config, &words, Some(memory)) {
        Ok(bytes) => bytes,
        Err(e) if e.is::<endgame::Refused>() => return Ok(None),
        Err(e) => return Err(wolges_err(e)),
    };
    // as many nodes as the bytes hold, and room for an empty lexicon's two
    let mut graph = kwg::Kwg(Vec::new());
    if endgame::room_in(Some(memory), &mut graph.0, (bytes.len() / 4).max(2)).is_err() {
        return Ok(None);
    }
    graph.refill_from_bytes(bytes).map_err(wolges_err)?;
    drop(builder);
    drop(words);
    Ok(Some(graph))
}

// build_kbwg: the board's prune of the lexicon's graph (precached whole), as
// kbwg bytes (precache_kbwg takes them): the words endgame_new and sim_new
// prune to, made into the same graph. With max_memory_mb (MiB) the prune is
// taken within it, as theirs is, and refused (out_of_memory) where it has not
// room. An endgame or sim given the bytes so precached, with pruned: true,
// takes them as its graph and prunes nothing again
#[derive(serde::Deserialize)]
struct BuildKbwgRequest {
    lexicon: String,
    rules: String,
    #[serde(rename = "board")]
    board_tiles: Vec<Vec<i8>>,
    #[serde(deserialize_with = "nullable")]
    max_memory_mb: Option<usize>,
}

#[wasm_bindgen]
pub fn build_kbwg(req_str: String) -> Result<Vec<u8>, JsValue> {
    Ok(do_build_kbwg(&req_str, page_memory)?)
}

fn do_build_kbwg(req_str: &str, memory: fn() -> usize) -> Result<Vec<u8>, String> {
    let req = serde_json::from_str::<BuildKbwgRequest>(req_str).map_err(err_to_str)?;
    let kwg = (CACHED_KWG.read().map_err(err_to_str)?)
        .get(&req.lexicon)
        .cloned()
        .ok_or("missing kwg")?;
    let game_config = (CACHED_GAME_CONFIG.read().map_err(err_to_str)?)
        .get(&req.rules)
        .cloned()
        .ok_or("missing game_config")?;
    if !kwg.fits_alphabet(game_config.alphabet().len()) {
        return Err(format!(
            "lexicon: has tiles the {} rules do not have",
            error::Quoted(&req.rules)
        ));
    }
    let limit = req.max_memory_mb.map(|mb| endgame::MemoryLimit {
        bytes: cap_bytes(mb.saturating_mul(1 << 20), page_size()),
        held: memory,
        reserved: Some(&RESERVED),
    });
    let mut kibitzer = kibitzer::Kibitzer::new();
    kibitzer
        .prepare(&game_config, &[], &req.board_tiles)
        .map_err(wolges_err)?;
    let memory = limit.as_ref();
    let mut words = Vec::<bites::Bites>::new();
    let mut refused = false;
    let mut generator = game_config.lend()?;
    let pruned = generator.gen_remaining_words_within(
        &movegen::BoardSnapshot::new(
            &kibitzer.board_tiles,
            &game_config,
            &movegen::Vocab::bare(&kwg.kwg),
            &game_config.no_leaves,
        ),
        memory,
        |word: &[u8]| {
            // a word too long to be held in its Bites takes its tiles' bytes
            // too
            refused = refused
                || endgame::room_in(memory, &mut words, 1).is_err()
                || (word.len() >= std::mem::size_of::<bites::Bites>()
                    && memory.is_some_and(|memory| !memory.has_room(word.len())));
            if !refused {
                words.push(word.into());
            }
        },
    );
    generator.let_go_of_prune();
    drop(generator);
    if pruned.is_err() || refused {
        return Err(OUT_OF_MEMORY.into());
    }
    let mut builder = build::Builder::default();
    let bytes = match builder.build_for_game_within(&game_config, &words, memory) {
        Ok(bytes) => bytes,
        Err(e) if e.is::<endgame::Refused>() => return Err(OUT_OF_MEMORY.into()),
        Err(e) => return Err(wolges_err(e)),
    };
    let mut out = Vec::new();
    endgame::room_in(memory, &mut out, bytes.len()).map_err(|_| OUT_OF_MEMORY)?;
    out.extend_from_slice(bytes);
    Ok(out)
}

// pruned_kwg's graph, made in graph's nodes. The words and the builder live
// only as long as the prune, and the lent generator lets go of what it pruned
// with, so nothing build-sized outlives the request
fn prune_into(
    game_config: &CachedRules,
    board_tiles: &[u8],
    lexicon: &CachedKwg,
    graph: &mut Kwg,
) -> Result<(), String> {
    let mut words = Vec::<bites::Bites>::new();
    let mut generator = game_config.lend()?;
    generator
        .gen_remaining_words(
            &movegen::BoardSnapshot::new(
                board_tiles,
                game_config,
                &movegen::Vocab::bare(&lexicon.kwg),
                &game_config.no_leaves,
            ),
            |word: &[u8]| words.push(word.into()),
        )
        .map_err(wolges_err)?;
    generator.let_go_of_prune();
    drop(generator);
    graph
        .refill_from_bytes(
            build::Builder::default()
                .build_for_game(game_config, &words)
                .map_err(wolges_err)?,
        )
        .map_err(wolges_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    // a clock that stands still, so that no step's search stops
    fn no_time() -> std::time::Duration {
        std::time::Duration::ZERO
    }

    #[test]
    fn the_answer_pool_retains_the_previous_size_until_it_stays_small() {
        let rules = CachedRules::new(game_config::make_english_game_config()).unwrap();
        let ordinary = "reply".repeat(1024);
        assert!(try_json_kept(&rules, &ordinary).unwrap().is_some());
        let capacity = || rules.answers.lock().unwrap()[0].capacity();
        let large = capacity();
        assert_eq!(try_json_kept(&rules, &2).unwrap().as_deref(), Some("2"));
        assert_eq!(capacity(), large);
        assert!(try_json_kept(&rules, &ordinary).unwrap().is_some());
        assert_eq!(capacity(), large);
        assert!(try_json_kept(&rules, &2).unwrap().is_some());
        assert!(try_json_kept(&rules, &2).unwrap().is_some());
        assert!(capacity() < large);
    }

    // the rules are wolges's own, fixed when the wasm is built, so the
    // reckoning of each one's best play that a game made at run time needs is
    // done here, not as a table loads: each must leave a play's score the half
    // of an equity LEAVE_LIMIT does not take
    #[test]
    fn every_rules_takes_leaves_up_to_the_limit() {
        do_this_on_startup().unwrap();
        let rules = CACHED_GAME_CONFIG.read().unwrap();
        assert!(!rules.is_empty());
        for (name, game_config) in rules.iter() {
            assert!(
                game_config
                    .check_leaves((-LEAVE_LIMIT, LEAVE_LIMIT))
                    .is_ok(),
                "{name}"
            );
        }
    }

    // every rules name is cached at startup in pairs: each WordSmog one is the
    // CrosswordGame one of its name under the jumbled rules
    #[test]
    fn every_rules_name_is_cached_classic_and_jumbled_in_pairs() {
        do_this_on_startup().unwrap();
        let rules = CACHED_GAME_CONFIG.read().unwrap();
        let mut classic = 0;
        for (name, game_config) in rules.iter() {
            let Some(rest) = name.strip_prefix("CrosswordGame") else {
                assert!(name.starts_with("WordSmog"), "{name}");
                continue;
            };
            classic += 1;
            let jumbled = &rules[&format!("WordSmog{rest}")];
            assert!(
                matches!(game_config.game_rules(), game_config::GameRules::Classic),
                "{name}"
            );
            assert!(
                matches!(jumbled.game_rules(), game_config::GameRules::Jumbled),
                "{name}"
            );
            assert_eq!(jumbled.alphabet().len(), game_config.alphabet().len());
            assert_eq!(
                jumbled.board_layout().dim().rows,
                game_config.board_layout().dim().rows
            );
            assert_eq!(jumbled.rack_size(), game_config.rack_size());
        }
        assert_eq!((classic, rules.len()), (14, 28));
    }

    // english tiles
    const A: u8 = 1;
    const C: u8 = 3;
    const E: u8 = 5;
    const S: u8 = 19;
    const T: u8 = 20;

    // a lexicon of a few words cached under this name, beside the rules and
    // the empty leaves startup caches
    fn tiny_lexicon(name: &str) {
        tiny_lexicon_for(name, false);
    }

    // the same, for jumbled rules as well: a graph of the words' alphagrams
    fn tiny_lexicon_for(name: &str, jumbled: bool) {
        do_this_on_startup().unwrap();
        let mut words = [
            &[A, T][..],
            &[T, A],
            &[A, S],
            &[E, S],
            &[E, T],
            &[C, A, T],
            &[A, C, T],
            &[C, A, T, S],
            &[S, C, A, T],
            &[A, C, T, S],
            &[E, A, T],
            &[A, T, E],
            &[T, E, A],
            &[E, T, A],
            &[E, A, T, S],
            &[S, E, A, T],
            &[T, E, A, S],
            &[S, A, T],
            &[S, E, T],
        ]
        .iter()
        .map(|&word| word.into())
        .collect::<Vec<bites::Bites>>();
        words.sort_unstable();
        let bytes = if jumbled {
            build::build(
                build::BuildContent::DawgOnly,
                build::BuildLayout::Wolges,
                build::BuildOrder::Sorted,
                &build::make_alphagrams(&words).unwrap(),
            )
        } else {
            build::build(
                build::BuildContent::Gaddawg,
                build::BuildLayout::Wolges,
                build::BuildOrder::Sorted,
                &words,
            )
        }
        .unwrap();
        let graph = Kwg::from_reader::<kwg::Node22>(bytes.len(), |at, piece| {
            piece.copy_from_slice(&bytes[at..at + piece.len()])
        })
        .unwrap();
        CACHED_KWG
            .write()
            .unwrap()
            .insert(name.into(), CachedKwg::new(graph).into());
    }

    // an empty board but for CAT across row 7 from column 6, as json
    fn cat_board() -> String {
        let mut board = vec![vec![0i8; 15]; 15];
        board[7][6] = C as i8;
        board[7][7] = A as i8;
        board[7][8] = T as i8;
        serde_json::to_string(&board).unwrap()
    }

    // a request as json: the fields given (a json object), and every other one
    // as rest has it
    fn sent(rest: serde_json::Value, given: &str) -> String {
        let mut request = rest;
        let given = serde_json::from_str::<serde_json::Value>(given).unwrap();
        for (field, value) in given.as_object().unwrap() {
            request[field] = value.clone();
        }
        request.to_string()
    }

    // each a request of its kind as json: the fields given, and every other
    // one at the value that turns its option off
    fn infer_request(given: &str) -> String {
        sent(serde_json::json!({"list": 0, "weigh_passes": false}), given)
    }

    fn sim_new_request(given: &str) -> String {
        sent(
            serde_json::json!({
                "shortlist": null, "known": [], "kept": [], "inferred": null,
                "opponents_pass": false, "seed": null, "part": 0, "parts": 1,
                "max_memory_mb": null, "pruned": false, "positional": null,
                "endgame_search": null, "emptying_search": null, "exact_emptying": false,
                "opponent_unknown": [], "compare_random": false, "stratified": true,
                "rack_whole": true,
            }),
            given,
        )
    }

    fn sim_step_request(given: &str) -> String {
        sent(
            serde_json::json!({
                "iterations": null, "ms": null, "prune_every": null, "prune_z": null,
                "prune_decided": null, "against": null, "against_id": null,
                "compact": false, "max_memory_mb": null,
            }),
            given,
        )
    }

    fn threats_request(given: &str) -> String {
        sent(
            serde_json::json!({
                "rack": [], "unseen": null, "known": [], "kept": [], "inferred": null,
                "count": null, "ms": null, "seed": null, "square": null,
            }),
            given,
        )
    }

    fn threats_step_request(given: &str) -> String {
        sent(
            serde_json::json!({"ms": null, "count": null, "square": null}),
            given,
        )
    }

    fn endgame_new_request(given: &str) -> String {
        sent(
            serde_json::json!({
                "shortlist": null, "root_ids": null, "known": [], "max_memory_mb": null,
                "root_moves": null, "reserve_mb": null, "pruned": false, "model": null,
                "exchanges": null, "warm_from": null, "part": null, "estimates": false,
                "cuts": null, "mover_unknown": 0,
            }),
            given,
        )
    }

    fn endgame_step_request(given: &str) -> String {
        sent(
            serde_json::json!({
                "ms": null, "priority": null, "first_moves_ms": null, "draws_of": null,
                "draws_range": null, "drawn_range": null, "candidates_range": null,
                "brief": false,
            }),
            given,
        )
    }

    // a play as a sim play: no bonus, not challenged off
    fn sim_play(play: &str) -> String {
        sent(
            serde_json::json!({"bonus": 0, "challenged_off": false}),
            play,
        )
    }

    #[test]
    fn hooks_give_the_letters_that_fit_every_empty_square_beside_a_tile() {
        tiny_lexicon("tiny-hooks");
        let req = format!(
            r#"{{"board":{},"lexicon":"tiny-hooks","rules":"CrosswordGame"}}"#,
            cat_board()
        );
        let answer = serde_json::from_str::<serde_json::Value>(&do_hooks(&req).unwrap()).unwrap();
        // every empty square beside CAT, row by row. Above C nothing makes a
        // word down; above A, T (ta); above T, A or E (at, et); left of CAT, S
        // (scat); right of it, S (cats); below C nothing; below A, S or T (as,
        // at); below T, A (ta)
        assert_eq!(
            answer,
            serde_json::json!({"squares": [
                {"row": 6, "col": 6, "across": null, "down": []},
                {"row": 6, "col": 7, "across": null, "down": [T]},
                {"row": 6, "col": 8, "across": null, "down": [A, E]},
                {"row": 7, "col": 5, "across": [S], "down": null},
                {"row": 7, "col": 9, "across": [S], "down": null},
                {"row": 8, "col": 6, "across": null, "down": []},
                {"row": 8, "col": 7, "across": null, "down": [S, T]},
                {"row": 8, "col": 8, "across": null, "down": [A]},
            ]})
        );
    }

    // the same under jumbled rules, on a graph of the words' alphagrams: a
    // run's tiles and the letter make a word in any order, so above A, S as
    // well as T (as), and below T, E as well as A (et)
    #[test]
    fn hooks_under_jumbled_rules_take_the_letters_in_any_order() {
        tiny_lexicon_for("tiny-hooks-jumbled", true);
        let req = format!(
            r#"{{"board":{},"lexicon":"tiny-hooks-jumbled","rules":"WordSmog"}}"#,
            cat_board()
        );
        let answer = serde_json::from_str::<serde_json::Value>(&do_hooks(&req).unwrap()).unwrap();
        assert_eq!(
            answer,
            serde_json::json!({"squares": [
                {"row": 6, "col": 6, "across": null, "down": []},
                {"row": 6, "col": 7, "across": null, "down": [S, T]},
                {"row": 6, "col": 8, "across": null, "down": [A, E]},
                {"row": 7, "col": 5, "across": [S], "down": null},
                {"row": 7, "col": 9, "across": [S], "down": null},
                {"row": 8, "col": 6, "across": null, "down": []},
                {"row": 8, "col": 7, "across": null, "down": [S, T]},
                {"row": 8, "col": 8, "across": null, "down": [A, E]},
            ]})
        );
    }

    // a sim of this board, seed 7, scores level, with what more is given; its
    // plies wolges's own sims' unless that gives them
    fn sim_of(lexicon: &str, board: &str, more: &str) -> u32 {
        tiny_lexicon(lexicon);
        let plies = if more.contains(r#""plies""#) {
            String::new()
        } else {
            format!(r#","plies":{}"#, move_picker::DEFAULT_NUM_SIM_PLIES)
        };
        do_sim_new(&sim_new_request(&format!(
            r#"{{"rack":[{S},{E},{A},{T}],"board":{board},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"seed":7{plies}{more}}}"#
        )))
        .unwrap()
    }

    // S hooked onto CAT, making CATS
    const CATS: &str = r#"{"action":"play","down":false,"lane":7,"idx":6,"word":[0,0,0,19],"bonus":0,"challenged_off":false}"#;
    // a pass
    const PASS: &str = r#"{"action":"exchange","tiles":[]}"#;
    // A above T, making AT down
    const AT: &str = r#"{"action":"play","down":true,"lane":8,"idx":6,"word":[1,0],"bonus":0,"challenged_off":false}"#;
    // S before CAT, making SCAT
    const SCAT: &str = r#"{"action":"play","down":false,"lane":7,"idx":5,"word":[19,0,0,0],"bonus":0,"challenged_off":false}"#;

    #[test]
    fn analysis_refuses_malformed_plays_before_scoring() {
        let lexicon = "bad-analysis-plays";
        let sim = sim_of(lexicon, &cat_board(), "");
        let bad = serde_json::json!({
            "action":"play", "down":false, "lane":7, "idx":6,
            "word":[0, 0, 0, -128], "score":0, "bonus":0, "challenged_off":false,
        });
        let err = do_sim_change(sim, &format!("[{bad}]"), SimChange::Add).unwrap_err();
        assert!(err.contains("invalid blank tile"), "{err}");
        do_sim_free(sim).unwrap();

        let mut request = serde_json::json!({
            "rack":[S, E, A, T], "board":report(&cat_board()),
            "lexicon":lexicon, "leave":"noleave", "rules":"CrosswordGame",
            "play":bad, "fuzz":3.0, "list":0, "weigh_passes":false,
        });
        let err = do_infer(&request.to_string()).unwrap_err();
        assert!(err.contains("invalid blank tile"), "{err}");
        for (play, error) in [
            (
                serde_json::json!({
                    "action":"play", "down":false, "lane":-1, "idx":6, "word":[A,S],
                    "bonus":0, "challenged_off":false,
                }),
                "outside the board",
            ),
            (
                serde_json::json!({
                    "action":"play", "down":true, "lane":7, "idx":14, "word":[A,S],
                    "bonus":0, "challenged_off":false,
                }),
                "outside the board",
            ),
            (
                serde_json::json!({
                    "action":"play", "down":false, "lane":7, "idx":6, "word":[127,S],
                    "bonus":0, "challenged_off":false,
                }),
                "outside the alphabet",
            ),
            (
                serde_json::json!({
                    "action":"exchange", "tiles":[0,0,0,0,0,0,0,0],
                }),
                "at most 7",
            ),
        ] {
            request["play"] = play;
            let err = do_infer(&request.to_string()).unwrap_err();
            assert!(err.contains(error), "{err}");
        }

        let mut bad_score = bad.clone();
        bad_score["word"] = serde_json::json!([0, 0, 0, S]);
        bad_score["score"] = serde_json::json!(i32::MAX);
        request["plays"] = serde_json::json!([bad, bad_score, report(PASS)]);
        let kwg = CACHED_KWG.read().unwrap()[lexicon].clone();
        let score = serde_json::from_value::<ScoreRequest>(request).unwrap();
        let result = report(&do_play_score(score, &kwg).unwrap());
        assert_eq!(result[0]["error"], "invalid blank tile");
        assert_eq!(result[1]["error"], "score out of range");
        assert_eq!(result[2]["result"], "scored");
    }

    // a play added again, in the same call or a later one, answers the id it
    // has, a new one the next id
    #[test]
    fn a_shortlist_answers_a_play_added_again_by_its_id() {
        let lexicon = "shortlist-again";
        tiny_lexicon(lexicon);
        let position = serde_json::json!({
            "rack": [T, A, S, E],
            "board": report(&cat_board()),
            "lexicon": lexicon,
            "rules": "CrosswordGame",
        });
        let shortlist = shortlist::do_new(&position.to_string()).unwrap();
        let swap = format!(r#"{{"action":"exchange","tiles":[{T}]}}"#);
        assert_eq!(
            shortlist::do_add(shortlist, &format!("[{swap},{swap},{CATS}]")).unwrap(),
            [0, 0, 1]
        );
        assert_eq!(
            shortlist::do_add(shortlist, &format!("[{CATS},{PASS},{swap},{PASS}]")).unwrap(),
            [1, 2, 0, 2]
        );
        let plays = report(&shortlist::do_plays(shortlist).unwrap());
        assert_eq!(plays.as_array().unwrap().len(), 3, "{plays}");
        let mut plus5 = report(CATS);
        plus5["bonus"] = serde_json::json!(5);
        let mut off = report(CATS);
        off["challenged_off"] = serde_json::json!(true);
        assert_eq!(
            shortlist::do_add(shortlist, &format!("[{plus5},{off}]")).unwrap(),
            [1, 1]
        );
        shortlist::do_free(shortlist).unwrap();
    }

    // an id given twice in one call is changed once, the second time found as
    // the first left it: added, then running; removed, then absent. A removal
    // keeps the others in their order, and an id removed may be added again
    #[test]
    fn a_sim_changes_an_id_given_twice_once() {
        let lexicon = "sim-ids-twice";
        tiny_lexicon(lexicon);
        let request = serde_json::json!({
            "rack": [S, E, A, T], "board": report(&cat_board()), "lexicon": lexicon,
            "rules": "CrosswordGame", "leave": "noleave", "scores": [0, 0], "turn": 0,
            "zero_turns": 0, "pass_turns": 0, "plies": 2, "seed": 7,
        });
        let shortlist = shortlist::do_new(&request.to_string()).unwrap();
        let swap = format!(r#"{{"action":"exchange","tiles":[{T}]}}"#);
        let ids = shortlist::do_add(shortlist, &format!("[{CATS},{PASS},{swap}]")).unwrap();
        let mut request = request;
        request["shortlist"] = serde_json::json!(shortlist);
        let sim = do_sim_new(&sim_new_request(&request.to_string())).unwrap();
        let change = |ids: &[u32], change| do_sim_change_ids(sim, ids, change).unwrap();
        let (cats, pass, swap) = (ids[0], ids[1], ids[2]);
        assert_eq!(
            change(&[cats, cats, pass, swap], SimChange::Add),
            [0, 1, 0, 0]
        );
        assert_eq!(change(&[pass, pass, swap], SimChange::Remove), [1, 0, 1]);
        assert_eq!(change(&[cats, pass, swap], SimChange::Pause), [1, 0, 0]);
        assert_eq!(change(&[swap, cats], SimChange::Add), [0, 2]);
        let answer = report(
            &do_sim_step(
                sim,
                &sim_step_request(r#"{"iterations":0,"prune":false,"compact":true}"#),
                || 0.0,
                no_time,
            )
            .unwrap(),
        );
        let order = (answer["candidates"].as_array().unwrap().iter())
            .map(|candidate| candidate["id"].clone())
            .collect::<Vec<_>>();
        assert_eq!(order, [serde_json::json!(cats), serde_json::json!(swap)]);
        do_sim_free(sim).unwrap();
        shortlist::do_free(shortlist).unwrap();
    }

    #[test]
    fn a_sim_pins_and_unpins_by_id() {
        let lexicon = "sim-ids-pin";
        tiny_lexicon(lexicon);
        let request = serde_json::json!({
            "rack": [S, E, A, T], "board": report(&cat_board()), "lexicon": lexicon,
            "rules": "CrosswordGame", "leave": "noleave", "scores": [0, 0], "turn": 0,
            "zero_turns": 0, "pass_turns": 0, "plies": 2, "seed": 7,
        });
        let shortlist = shortlist::do_new(&request.to_string()).unwrap();
        let ids = shortlist::do_add(shortlist, &format!("[{CATS},{PASS}]")).unwrap();
        let mut request = request;
        request["shortlist"] = serde_json::json!(shortlist);
        let sim = do_sim_new(&sim_new_request(&request.to_string())).unwrap();
        let change = |ids: &[u32], change| do_sim_change_ids(sim, ids, change).unwrap();
        let (cats, pass) = (ids[0], ids[1]);
        assert_eq!(change(&[cats], SimChange::Add.into()), [0]);
        assert_eq!(change(&[cats, pass], CandidateChange::Pin), [1, 0]);
        assert_eq!(change(&[cats], CandidateChange::Unpin), [1]);
        let answer = report(
            &do_sim_step(
                sim,
                &sim_step_request(r#"{"iterations":0,"prune":false,"compact":true}"#),
                || 0.0,
                no_time,
            )
            .unwrap(),
        );
        let pinned = (answer["candidates"].as_array().unwrap().iter())
            .map(|candidate| (candidate["id"].clone(), candidate.get("pinned").cloned()))
            .collect::<Vec<_>>();
        assert_eq!(
            pinned,
            [
                (serde_json::json!(cats), None),
                (serde_json::json!(pass), Some(serde_json::json!(true))),
            ]
        );
        do_sim_free(sim).unwrap();
        shortlist::do_free(shortlist).unwrap();
    }

    #[test]
    fn sim_and_shortlist_keep_the_same_moves_by_id() {
        let lexicon = "sim-shortlist";
        tiny_lexicon(lexicon);
        let board = cat_board();
        let position = serde_json::json!({
            "rack": [T, A, S, E],
            "board": report(&board),
            "lexicon": lexicon,
            "rules": "CrosswordGame",
        });
        let shortlist = shortlist::do_new(&position.to_string()).unwrap();
        let candidates = format!("[{CATS},{PASS}]");

        let bad = format!(
            r#"[{PASS},{{"action":"play","down":false,"lane":7,"idx":6,"word":[0,0,0,-128],"bonus":0,"challenged_off":false}}]"#
        );
        assert!(shortlist::do_add(shortlist, &bad).is_err());
        assert_eq!(
            report(&shortlist::do_plays(shortlist).unwrap()),
            serde_json::json!([])
        );
        let ids = shortlist::do_add(shortlist, &candidates).unwrap();
        assert_eq!(ids, [0, 1]);
        assert_eq!(
            shortlist::do_add(shortlist, &format!("[{PASS},{CATS},{PASS}]")).unwrap(),
            [1, 0, 1]
        );
        let canonical = report(&shortlist::do_plays(shortlist).unwrap());

        let mut request = position;
        request["rack"] = serde_json::json!([S, E, A, T]);
        request["leave"] = serde_json::json!("noleave");
        request["scores"] = serde_json::json!([0, 0]);
        request["turn"] = serde_json::json!(0);
        request["zero_turns"] = serde_json::json!(0);
        request["pass_turns"] = serde_json::json!(0);
        request["plies"] = serde_json::json!(2);
        request["seed"] = serde_json::json!(7);
        let legacy = do_sim_new(&sim_new_request(&request.to_string())).unwrap();
        do_sim_change(legacy, &candidates, SimChange::Add).unwrap();

        request["shortlist"] = serde_json::json!(shortlist);
        let sim = do_sim_new(&sim_new_request(&request.to_string())).unwrap();
        assert!(do_sim_change_ids(sim, &[ids[0], u32::MAX], SimChange::Add).is_err());
        assert_eq!(
            do_sim_change_ids(sim, &ids, SimChange::Add).unwrap(),
            [0, 0]
        );
        assert!(do_sim_change_ids(sim, &[ids[0], u32::MAX], SimChange::Pause).is_err());
        assert_eq!(
            do_sim_change_ids(sim, &ids, SimChange::Pause).unwrap(),
            [1, 1]
        );
        assert_eq!(
            do_sim_change_ids(sim, &ids, SimChange::Resume).unwrap(),
            [2, 2]
        );

        let plain = sim_step_request(r#"{"iterations":2,"prune":false}"#);
        let actual = report(&do_sim_step(sim, &plain, || 0.0, no_time).unwrap());
        assert_eq!(
            actual,
            report(&do_sim_step(legacy, &plain, || 0.0, no_time).unwrap())
        );
        let mut compact = report(
            &do_sim_step(
                sim,
                &sim_step_request(
                    r#"{"iterations":0,"prune":false,"compact":true,"against_id":1}"#,
                ),
                || 0.0,
                no_time,
            )
            .unwrap(),
        );
        for (i, candidate) in compact["candidates"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let full = &actual["candidates"][i]["play"];
            assert_eq!(candidate["id"], ids[i]);
            let body = candidate.as_object_mut().unwrap();
            assert!(!body.contains_key("play"));
            assert_eq!(body["static_equity"].as_f64(), full["equity"].as_f64());
            assert_eq!(canonical[i]["action"], full["action"]);
            assert!(body.contains_key("against"));
        }

        request["rack"] = serde_json::json!([S, E, A]);
        assert!(
            do_sim_new(&sim_new_request(&request.to_string()))
                .unwrap_err()
                .contains("differ")
        );
        shortlist::do_free(shortlist).unwrap();
        assert!(shortlist::do_plays(shortlist).is_err());
        assert_eq!(
            do_sim_change_ids(sim, &ids, SimChange::Remove).unwrap(),
            [1, 1]
        );
        assert_eq!(
            do_sim_change_ids(sim, &ids, SimChange::Remove).unwrap(),
            [0, 0]
        );
        do_sim_free(sim).unwrap();
        do_sim_free(legacy).unwrap();
    }

    // a sim of CAT's board with CATS and a pass as its candidates
    fn cat_sim(lexicon: &str) -> u32 {
        let sim = sim_of(lexicon, &cat_board(), "");
        do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
        sim
    }

    fn report(answer: &str) -> serde_json::Value {
        serde_json::from_str(answer).unwrap()
    }

    fn step(sim: u32, req: &str) -> serde_json::Value {
        report(&do_sim_step(sim, &sim_step_request(req), || 0.0, no_time).unwrap())
    }

    // a step's fields to prune as wolges's own sims prune (every PRUNE_CADENCE
    // iterations, the z of a whole default sim), decided within this margin
    fn pruning(decided: f64) -> String {
        format!(
            r#""prune":true,"prune_every":{},"prune_z":{:?},"prune_decided":{decided:?}"#,
            move_picker::PRUNE_CADENCE,
            move_picker::paired_z(move_picker::DEFAULT_NUM_SIM_ITERS)
        )
    }

    fn do_sim_add(handle: u32, plays: &str) -> Result<String, String> {
        do_sim_change(handle, plays, SimChange::Add)
    }

    fn states(answer: &serde_json::Value) -> Vec<String> {
        (answer["candidates"].as_array().unwrap().iter())
            .map(|c| c["state"].as_str().unwrap().to_string())
            .collect()
    }

    fn ns(answer: &serde_json::Value) -> Vec<u64> {
        (answer["candidates"].as_array().unwrap().iter())
            .map(|c| c["n"].as_u64().unwrap())
            .collect()
    }

    #[test]
    fn a_sim_stepped_in_parts_is_the_sim_stepped_at_once() {
        let a = cat_sim("tiny-sim-a");
        let b = cat_sim("tiny-sim-b");
        step(a, r#"{"iterations":3,"prune":false}"#);
        let in_parts = step(a, r#"{"iterations":2,"prune":false}"#);
        let at_once = step(b, r#"{"iterations":5,"prune":false}"#);
        assert_eq!(in_parts["iterations"], 5);
        assert_eq!(in_parts["stepped"], 2);
        assert_eq!(at_once["stepped"], 5);
        assert_eq!(in_parts["candidates"], at_once["candidates"]);
        let first = &at_once["candidates"][0];
        assert_eq!(first["n"], 5);
        assert_eq!(first["state"], "running");
        assert_eq!(first["play"]["word"], serde_json::json!([0, 0, 0, S]));
        // the hooked S scores C, A, T, and S: 3, 1, 1, and 1
        assert_eq!(first["play"]["score"], 6);
        // the plies wolges's own sims play by default, each reached by every
        // rollout here, none taking a whole rack: the tiny lexicon's words are
        // four tiles at most
        let plies = first["plies"].as_array().unwrap();
        assert_eq!(plies.len(), move_picker::DEFAULT_NUM_SIM_PLIES);
        for ply in plies {
            assert_eq!(ply["n"], 5);
            assert_eq!(ply["bingo"], 0.0);
        }

        // iterations 0 reads it as it is
        let read = step(b, r#"{"iterations":0,"prune":false}"#);
        assert_eq!(
            (read["iterations"].clone(), read["stepped"].clone()),
            (5.into(), 0.into())
        );
        assert_eq!(read["candidates"], at_once["candidates"]);
        assert_eq!(step(b, r#"{"prune":false}"#), read);
        do_sim_free(a).unwrap();
        do_sim_free(b).unwrap();
    }

    // what a candidate's rollouts come to depends on the seed and the
    // iteration alone, never on the other candidates: so workers may share one
    // sim's candidates out among them
    #[test]
    fn a_candidates_rollouts_are_the_same_whatever_shares_its_sim() {
        let all = cat_sim("tiny-sim-share");
        do_sim_add(all, &format!("[{AT}]")).unwrap();
        let alone = sim_of("tiny-sim-share", &cat_board(), "");
        do_sim_add(alone, &format!("[{AT}]")).unwrap();
        let all = step(all, r#"{"iterations":20,"prune":false}"#);
        let alone = step(alone, r#"{"iterations":20,"prune":false}"#);
        assert_eq!(all["candidates"][2], alone["candidates"][0]);
    }

    // a sim run in parts, pooled, is the sim run whole: the same iterations,
    // so the same n and, but for rounding, the same statistics
    #[test]
    fn a_sims_parts_together_are_the_whole_sim() {
        let whole = sim_of("tiny-sim-parts", &cat_board(), "");
        let parts = (0..3)
            .map(|part| {
                sim_of(
                    "tiny-sim-parts",
                    &cat_board(),
                    &format!(r#","part":{part},"parts":3"#),
                )
            })
            .collect::<Vec<_>>();
        for &sim in std::iter::once(&whole).chain(&parts) {
            do_sim_add(sim, &format!("[{CATS},{PASS},{AT}]")).unwrap();
        }
        let whole = step(whole, r#"{"iterations":12,"prune":false}"#);
        // a part prunes only when asked, so these steps run every candidate
        let parts = (parts.iter())
            .map(|&sim| step(sim, r#"{"iterations":4,"prune":false}"#))
            .collect::<Vec<_>>();
        // the parts' statistics pooled: n summed, the mean n-weighted, and the
        // sum of squares each part's own plus its mean's distance from the
        // whole
        let pooled = |c: usize, stat: &str| {
            let parts = (parts.iter())
                .map(|part| {
                    let one = &part["candidates"][c];
                    (
                        one["n"].as_f64().unwrap(),
                        one[stat]["mean"].as_f64().unwrap(),
                        one[stat]["variance"].as_f64().unwrap(),
                    )
                })
                .collect::<Vec<_>>();
            let n = parts.iter().map(|p| p.0).sum::<f64>();
            let mean = parts.iter().map(|p| p.0 * p.1).sum::<f64>() / n;
            let sum_of_squares = (parts.iter())
                .map(|p| p.2 * (p.0 - 1.0) + p.0 * (p.1 - mean).powi(2))
                .sum::<f64>();
            (n, mean, sum_of_squares / (n - 1.0))
        };
        for c in 0..3 {
            let one = &whole["candidates"][c];
            assert_eq!(one["n"], 12);
            for stat in ["win", "equity", "objective"] {
                let (n, mean, variance) = pooled(c, stat);
                assert_eq!(n, 12.0);
                assert!(
                    (mean - one[stat]["mean"].as_f64().unwrap()).abs() < 1e-9,
                    "{c} {stat}"
                );
                assert!(
                    (variance - one[stat]["variance"].as_f64().unwrap()).abs() < 1e-6,
                    "{c} {stat}"
                );
            }
        }
        // each part numbers its iterations apart from the others
        assert_ne!(parts[0]["candidates"], parts[1]["candidates"]);
    }

    // a sim's plies are the caller's: sixteen is no cap, nor is any game's
    // length; each rollout plays on to the game's end once the bag is empty.
    // Every ply is reported, those no rollout reached as empty ones; no later
    // ply counts more rollouts than the one before
    #[test]
    fn a_sim_takes_any_plies_and_reports_each() {
        for plies in [2usize, 20, 1000] {
            let sim = sim_of(
                "tiny-sim-plies",
                &cat_board(),
                &format!(r#","plies":{plies}"#),
            );
            do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
            let answer = step(sim, r#"{"iterations":6,"prune":false}"#);
            assert_eq!(answer["iterations"], 6);
            for candidate in answer["candidates"].as_array().unwrap() {
                let counts = (candidate["plies"].as_array().unwrap().iter())
                    .map(|ply| ply["n"].as_u64().unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(counts.len(), plies);
                assert!(counts.windows(2).all(|w| w[0] >= w[1]), "{plies}");
                assert_eq!(Some(counts[0]), candidate["n"].as_u64(), "{plies}");
            }
            do_sim_free(sim).unwrap();
        }
    }

    // "plies": null is every ply to the game's end: each rollout as a sim of
    // more plies than any game here lasts plays it, the answer listing the
    // plies as far as the longest rollout reached
    #[test]
    fn a_sim_of_null_plies_rolls_out_to_the_games_end() {
        let sims = [r#","plies":null"#, r#","plies":1000"#]
            .map(|plies| sim_of("tiny-sim-many", &cat_board(), plies));
        for sim in sims {
            do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
        }
        let [many, long] = sims.map(|sim| step(sim, r#"{"iterations":6,"prune":false}"#));
        for sim in sims {
            do_sim_free(sim).unwrap();
        }
        for (m, l) in (many["candidates"].as_array().unwrap().iter())
            .zip(long["candidates"].as_array().unwrap())
        {
            let (m_plies, l_plies) = (
                m["plies"].as_array().unwrap(),
                l["plies"].as_array().unwrap(),
            );
            assert!(m_plies.len() > move_picker::DEFAULT_NUM_SIM_PLIES);
            assert_eq!(m_plies[..], l_plies[..m_plies.len()]);
            assert!(l_plies[m_plies.len()..].iter().all(|ply| ply["n"] == 0));
            for stat in ["n", "win", "equity", "objective"] {
                assert_eq!(m[stat], l[stat], "{stat}");
            }
        }
        // the plies listed end at the longest rollout's last
        assert!(
            (many["candidates"].as_array().unwrap().iter()).any(|c| c["plies"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["n"]
                != 0)
        );
    }

    // "opponents_pass": every ply of the opponent's in a rollout is a pass
    #[test]
    fn a_sims_opponents_may_pass_every_turn() {
        let sims = [r#","opponents_pass":true"#, ""]
            .map(|more| sim_of("tiny-sim-opponents-pass", &cat_board(), more));
        for sim in sims {
            do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
        }
        let [passing, playing] = sims.map(|sim| step(sim, r#"{"iterations":8,"prune":false}"#));
        for sim in sims {
            do_sim_free(sim).unwrap();
        }
        // the opponent's plies (the first after a candidate, then every other
        // one) with what each scored
        let theirs = |answer: &serde_json::Value| {
            (answer["candidates"].as_array().unwrap().iter())
                .flat_map(|c| c["plies"].as_array().unwrap().iter().step_by(2))
                .map(|ply| {
                    (
                        ply["n"].as_u64().unwrap(),
                        ply["score"]["mean"].as_f64().unwrap(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert!(
            theirs(&passing)
                .iter()
                .all(|&(n, score)| n > 0 && score == 0.0)
        );
        assert!(theirs(&playing).iter().any(|&(_, score)| score > 0.0));
    }

    // sim_set changes a live sim's plies and known tiles from the next
    // iteration on, its results kept, and leaves what it is not given
    #[test]
    fn a_live_sims_plies_and_known_tiles_change_its_results_kept() {
        let sim = cat_sim("tiny-sim-set");
        let before = step(sim, r#"{"iterations":4,"prune":false}"#);
        assert_eq!(report(&do_sim_set(sim, "{}").unwrap()), read_sim(sim));
        let set = report(&do_sim_set(sim, r#"{"plies":2}"#).unwrap());
        for (now, was) in (set["candidates"].as_array().unwrap().iter())
            .zip(before["candidates"].as_array().unwrap())
        {
            for stat in ["n", "win", "equity", "objective"] {
                assert_eq!(now[stat], was[stat], "{stat}");
            }
            assert_eq!(
                now["plies"].as_array().unwrap()[..],
                was["plies"].as_array().unwrap()[..2]
            );
        }
        let after = step(sim, r#"{"iterations":4,"prune":false}"#);
        assert_eq!(ns(&after), vec![8, 8]);
        for candidate in after["candidates"].as_array().unwrap() {
            let plies = candidate["plies"].as_array().unwrap();
            assert_eq!(plies.len(), 2);
            assert!(plies.iter().all(|ply| ply["n"] == 8));
        }
        // and those four iterations rolled out as a sim of two plies does
        let two = sim_of("tiny-sim-set", &cat_board(), r#","plies":2"#);
        do_sim_add(two, &format!("[{CATS},{PASS}]")).unwrap();
        step(two, r#"{"iterations":8,"prune":false}"#);
        {
            let sims = SIMS.lock().unwrap();
            for (now, fresh) in sims.live[&sim]
                .candidates
                .iter()
                .zip(&sims.live[&two].candidates)
            {
                assert_eq!(now.equities[4..], fresh.equities[4..]);
                assert_ne!(now.equities[..4], fresh.equities[..4]);
            }
        }
        do_sim_free(two).unwrap();

        // the opponent holds the known tiles each iteration from now on
        do_sim_set(sim, &format!(r#"{{"known":[{E},{E},0]}}"#)).unwrap();
        {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&sim).unwrap();
            for iteration in 9..=28 {
                sim.simmer.restore_prepared(&sim.pristine);
                sim.simmer.reseed(iteration_seed(sim.seed, iteration));
                sim.simmer
                    .prepare_iteration(Some(move_picker::stratum_at(sim.seed, iteration)))
                    .unwrap();
                let rack = &sim.simmer.prepared_state().players[1].rack;
                for (tile, count) in [(E, 2), (0, 1)] {
                    assert!(
                        rack.iter().filter(|&&t| t == tile).count() >= count,
                        "{rack:?}"
                    );
                }
            }
        }
        // more than are unseen: refused, and nothing changes
        let read = read_sim(sim);
        let err = do_sim_set(sim, r#"{"plies":3,"known":[0,0,0]}"#).unwrap_err();
        assert!(err.starts_with("known: "), "{err}");
        assert_eq!(read_sim(sim), read);
        do_sim_free(sim).unwrap();
    }

    // a sim as a step of no iterations reads it
    fn read_sim(sim: u32) -> serde_json::Value {
        step(sim, r#"{"iterations":0,"prune":false}"#)
    }

    // the tests that infer, one at a time, since infer holds one set of tables
    // and a test reads which
    static INFER_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn one_infer_test() -> std::sync::MutexGuard<'static, ()> {
        INFER_TESTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // a late board to infer on: the watcher's rack (S E A T) and fourteen
    // tiles unseen, CATS's S among them, off the board, so the opponent's
    // leaves are few to weigh, the bag still holding seven, so they may
    // exchange
    fn infer_board() -> String {
        late_board(&[S, E, A, T, A, C, E, E, S, T, B, D, F, G, H, I, I, J])
    }

    // CATS on the late board: S after its CAT
    const LATE_CATS: &str = r#"{"action":"play","down":false,"lane":2,"idx":6,"word":[0,0,0,19],"bonus":0,"challenged_off":false}"#;

    // infer answers as wolges's own inference does, weights made to sum to 1:
    // a new handle each time, the count, and as many of the likeliest as asked
    // (the likeliest first; none unless asked); fuzz the caller's, none below
    // 0; freed once
    #[test]
    fn known_tiles_with_kept_leaves_keep_the_leaves_holding_them() {
        let mut unseen = vec![0u8; 27];
        for tile in [A, A, E, S, T] {
            unseen[tile as usize] += 1;
        }
        let kept = |leaves: &[(&[u8], f64)]| {
            (leaves.iter())
                .map(|&(tiles, weight)| WeightedLeave {
                    tiles: tiles.to_vec(),
                    weight,
                })
                .collect::<Vec<_>>()
        };
        let both = kept(&[(&[A, E], 1.0), (&[S, T], 2.0), (&[A, S], 3.0)]);
        assert_eq!(
            kept_leaves_of(vec![A], both, 7, &unseen).unwrap(),
            [(vec![A, E], 1.0), (vec![A, S], 3.0)]
        );
        let none = kept(&[(&[S, T], 2.0)]);
        assert_eq!(
            kept_leaves_of(vec![A], none, 7, &unseen).unwrap(),
            [(vec![A], 1.0)]
        );
    }

    #[test]
    fn infer_answers_as_wolges_infers() {
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer");
        let rack = [S, E, A, T];
        let ask = |more: &str| {
            do_infer(&infer_request(&format!(
                r#"{{"rack":{rack:?},"board":{},"lexicon":"tiny-infer","leave":"noleave","rules":"CrosswordGame","play":{LATE_CATS}{more}}}"#,
                infer_board()
            )))
        };
        let fuzz = infer::FUZZ;
        let answer = ask(&format!(r#","fuzz":{fuzz},"list":{}"#, u32::MAX)).unwrap();

        let Tables {
            kwg,
            klv,
            game_config,
        } = tables("tiny-infer", "noleave", "CrosswordGame").unwrap();
        let mut kibitzer = kibitzer::Kibitzer::new();
        let board = serde_json::from_str::<Vec<Vec<i8>>>(&infer_board()).unwrap();
        kibitzer.prepare(&game_config, &rack, &board).unwrap();
        let play = serde_json::from_str::<SimPlay>(LATE_CATS)
            .unwrap()
            .to_play()
            .unwrap();
        let mut wolges = infer::kept_leaves_lean(
            &mut infer::InferTables::new(&game_config, &klv.klv).unwrap(),
            &mut movegen::KurniaMoveGenerator::<u32, false, false>::try_new(&game_config).unwrap(),
            &movegen::BoardSnapshot::new(
                &kibitzer.board_tiles,
                &game_config,
                &movegen::Vocab::bare(&kwg.kwg),
                &klv.klv,
            ),
            &rack,
            &play,
            infer::FUZZ,
            1,
        )
        .unwrap();
        assert!(!wolges.is_empty());
        let total = wolges.iter().map(|(_, weight)| weight).sum::<f64>();
        for (_, weight) in &mut wolges {
            *weight /= total;
        }
        wolges.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let listed = (wolges.into_iter())
            .map(|(tiles, weight)| WeightedLeave { tiles, weight })
            .collect::<Vec<_>>();
        // compared as text, as a weight read back from JSON can be off in its
        // last place
        let handle_of = |answer: &str| report(answer)["handle"].as_u64().unwrap() as u32;
        let want = |handle: u32, n: usize| {
            serde_json::to_string(&InferAnswer {
                handle,
                count: listed.len(),
                leaves: listed[..n].to_vec(),
                tiles: Vec::new(),
            })
            .unwrap()
        };
        // the answer as text but its tiles (checked below); a weight read back
        // from JSON can be off in its last place, so the text is compared
        let but_tiles = |answer: &str| {
            let cut = answer.find(r#","tiles":"#).unwrap();
            format!("{}}}", &answer[..cut])
        };
        let first = handle_of(&answer);
        assert_eq!(but_tiles(&answer), but_tiles(&want(first, listed.len())));
        let three = ask(&format!(r#","fuzz":{fuzz},"list":3"#)).unwrap();
        assert_eq!(but_tiles(&three), but_tiles(&want(first + 1, 3)));
        let none = ask(&format!(r#","fuzz":{fuzz}"#)).unwrap();
        assert_eq!(but_tiles(&none), but_tiles(&want(first + 2, 0)));
        // each tile over every leave, however many were listed: the tiles
        // unseen after CATS (its S on the board), a rack of 7 of them; a tile
        // unseen nowhere is {0, 0}, and the prior is the deal's alone
        let mut unseen = kibitzer.available_tally.clone();
        unseen[S as usize] -= 1;
        let total = unseen.iter().map(|&count| count as usize).sum::<usize>();
        let tiles = infer_tiles(
            &unseen,
            7.min(total),
            listed.iter().map(|leave| (&leave.tiles[..], leave.weight)),
        );
        for answer in [&answer, &three, &none] {
            let found = report(answer)["tiles"].as_array().unwrap().clone();
            assert_eq!(found.len(), unseen.len());
            for (tile, (found, want)) in found.iter().zip(&tiles).enumerate() {
                let held = found["held"].as_f64().unwrap();
                let prior = found["prior"].as_f64().unwrap();
                assert!((held - want.held).abs() < 1e-9, "{tile}: {found}");
                assert_eq!(prior, want.prior, "{tile}");
                let left = total - unseen[tile] as usize;
                let deal = 1.0 - choose(left, 7.min(total)) / choose(total, 7.min(total));
                assert!((prior - deal).abs() < 1e-12, "{tile}");
                if unseen[tile] == 0 {
                    assert_eq!((held, prior), (0.0, 0.0), "{tile}");
                }
            }
        }
        for handle in first..first + 3 {
            do_infer_free(handle).unwrap();
        }
        let err = do_infer_free(first).unwrap_err();
        assert!(err.starts_with(&format!("inference {first}: ")), "{err}");

        // fuzz is the caller's to give: none below 0
        let err = ask(r#","fuzz":-1"#).unwrap_err();
        assert!(err.contains("fuzz"), "{err}");

        let adjusted = |field: &str, value: serde_json::Value| {
            let mut play = report(LATE_CATS);
            play[field] = value;
            report(
                &do_infer(&infer_request(&format!(
                    r#"{{"rack":{rack:?},"board":{},"lexicon":"tiny-infer","leave":"noleave","rules":"CrosswordGame","play":{play},"fuzz":{fuzz},"list":{}}}"#,
                    infer_board(),
                    u32::MAX
                )))
                .unwrap(),
            )
        };
        let whole = report(&answer);
        let plus5 = adjusted("bonus", serde_json::json!(5));
        assert_eq!(plus5["leaves"], whole["leaves"]);
        let off = adjusted("challenged_off", serde_json::json!(true));
        let off = off["leaves"].as_array().unwrap();
        let whole = whole["leaves"].as_array().unwrap();
        assert_eq!(off.len(), whole.len());
        let cats = match &play {
            movegen::Play::Place { word, .. } => (word.iter())
                .filter(|&&tile| tile != 0)
                .map(|&tile| if tile & 0x80 != 0 { 0 } else { tile })
                .collect::<Vec<_>>(),
            movegen::Play::Exchange { .. } => unreachable!(),
        };
        let tiles_of = |leave: &serde_json::Value| {
            serde_json::from_value::<Vec<u8>>(leave["tiles"].clone()).unwrap()
        };
        let mut held = off.iter().map(tiles_of).collect::<Vec<_>>();
        let mut want = (whole.iter())
            .map(|leave| {
                let mut tiles = tiles_of(leave);
                tiles.extend_from_slice(&cats);
                tiles.sort_unstable();
                tiles
            })
            .collect::<Vec<_>>();
        held.sort_unstable();
        want.sort_unstable();
        assert_eq!(held, want);
    }

    // a leave table of these leaves (in order) and values, laid out as a klv2
    fn leave_table(leaves: &[(&[u8], f32)]) -> CachedKlv {
        let words = (leaves.iter())
            .map(|&(tiles, _)| tiles.into())
            .collect::<Vec<bites::Bites>>();
        let graph = build::build(
            build::BuildContent::DawgOnly,
            build::BuildLayout::Wolges,
            build::BuildOrder::Sorted,
            &words,
        )
        .unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&((graph.len() / 4) as u32).to_le_bytes());
        bytes.extend_from_slice(&graph);
        bytes.extend_from_slice(&(leaves.len() as u32).to_le_bytes());
        for &(_, value) in leaves {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        CachedKlv::new(
            Klv::from_reader::<kwg::Node22>(bytes.len(), |at, piece| {
                piece.copy_from_slice(&bytes[at..at + piece.len()])
            })
            .unwrap(),
        )
        .unwrap()
    }

    // a leave table cached again under its name answers infer as it is now,
    // not as the inference tables made from the one before it would; another
    // table's tables, or other rules', take the place of those held; evicted,
    // a table takes its tables along
    #[test]
    fn infer_answers_from_a_leave_table_as_it_is_cached_now() {
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer-again");
        tiny_lexicon_for("tiny-infer-again-jumbled", true);
        // a lexicon and its rules
        const ENGLISH: (&str, &str) = ("tiny-infer-again", "CrosswordGame");
        const JUMBLED: (&str, &str) = ("tiny-infer-again-jumbled", "WordSmog");
        // every leave inferred, the handle freed
        let ask = |leave: &str, (lexicon, rules): (&str, &str)| {
            let answer = report(
                &do_infer(&infer_request(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"{leave}","rules":"{rules}","play":{LATE_CATS},"fuzz":{},"list":{}}}"#,
                    infer_board(),
                    infer::FUZZ,
                    u32::MAX
                )))
                .unwrap(),
            );
            do_infer_free(answer["handle"].as_u64().unwrap() as u32).unwrap();
            answer["leaves"].clone()
        };
        let made = |leave: &str, (_, rules): (&str, &str)| {
            (CACHED_INFER.lock().unwrap().as_ref())
                .is_some_and(|held| held.leave == leave && held.rules == rules)
        };
        let table = || CachedKlv::new(Klv::empty().unwrap()).unwrap();
        cache_klv("tiny-infer-again".into(), table()).unwrap();
        let before = ask("tiny-infer-again", ENGLISH);
        assert!(made("tiny-infer-again", ENGLISH));
        // the same table under other rules
        ask("tiny-infer-again", JUMBLED);
        assert!(made("tiny-infer-again", JUMBLED));
        // an E alone worth 100 points as a leave: a rack holding one would
        // sooner exchange the rest and keep it than play CATS
        let table = || leave_table(&[(&[E], 100.0)]);
        cache_klv("tiny-infer-again".into(), table()).unwrap();
        assert!(!made("tiny-infer-again", JUMBLED));
        let after = ask("tiny-infer-again", ENGLISH);
        assert_ne!(after, before);
        cache_klv("tiny-infer-fresh".into(), table()).unwrap();
        assert_eq!(after, ask("tiny-infer-fresh", ENGLISH));
        assert!(made("tiny-infer-fresh", ENGLISH) && !made("tiny-infer-again", ENGLISH));
        assert!(evict_klv("tiny-infer-fresh".into()).unwrap());
        assert!(!made("tiny-infer-fresh", ENGLISH));
    }

    // an inference exported and imported answers a sim as the original handle
    // does, under classic and jumbled rules, and exports the same bytes again;
    // bytes that do not add up, or carry a weight not finite, are refused
    #[test]
    fn an_imported_inference_sims_as_its_original() {
        let _one = one_infer_test();
        for (rules, jumbled) in [("CrosswordGame", false), ("WordSmog", true)] {
            let lexicon = format!("tiny-infer-share-{rules}");
            tiny_lexicon_for(&lexicon, jumbled);
            let handle = report(
                &do_infer(&infer_request(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"{rules}","play":{LATE_CATS},"fuzz":{}}}"#,
                    infer_board(),
                    infer::FUZZ
                )))
                .unwrap(),
            )["handle"]
                .as_u64()
                .unwrap() as u32;
            let bytes = do_infer_export(handle).unwrap();
            let imported = do_infer_import(&bytes).unwrap();
            assert_ne!(imported, handle);
            assert_eq!(do_infer_export(imported).unwrap(), bytes, "{rules}");
            let sim = |inferred: u32| {
                let sim = do_sim_new(&sim_new_request(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"{rules}","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"seed":7,"plies":2,"inferred":{inferred}}}"#,
                    infer_board()
                )))
                .unwrap();
                do_sim_add(sim, &format!("[{PASS}]")).unwrap();
                let answer = step(sim, r#"{"iterations":16,"prune":false}"#);
                do_sim_free(sim).unwrap();
                answer
            };
            assert_eq!(sim(imported), sim(handle), "{rules}");
            do_infer_free(handle).unwrap();
            do_infer_free(imported).unwrap();
            assert!(bytes.len() > 8 + 9, "{rules}");
            let mut long = bytes.clone();
            long.push(0);
            let mut lens = bytes.clone();
            lens[8] = lens[8].wrapping_add(1);
            let mut nan = bytes.clone();
            let at = nan.len() - 8;
            nan[at..].copy_from_slice(&f64::NAN.to_le_bytes());
            for (wrong, said) in [
                (&bytes[..0], "infer_import: the bytes"),
                (&bytes[..7], "infer_import: the bytes"),
                (&bytes[..bytes.len() - 1], "infer_import: the bytes"),
                (&long[..], "infer_import: the bytes"),
                (&lens[..], "infer_import: the bytes"),
                (&nan[..], "infer_import: a leave's weight"),
            ] {
                let err = do_infer_import(wrong).unwrap_err();
                assert!(err.starts_with(said), "{rules}: {err}");
            }
        }
        let empty = do_infer_import(&[0; 8]).unwrap();
        assert_eq!(do_infer_export(empty).unwrap(), [0; 8]);
        do_infer_free(empty).unwrap();
        assert!(
            do_infer_export(empty)
                .unwrap_err()
                .starts_with("inference ")
        );
    }

    // with the bag empty there is nothing to infer: the mover holds every tile
    // the watcher cannot see
    #[test]
    fn infer_with_an_empty_bag_answers_no_leaves() {
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer-late");
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        let answer = report(
            &do_infer(&infer_request(&format!(
                r#"{{"rack":{rack:?},"board":{},"lexicon":"tiny-infer-late","leave":"noleave","rules":"CrosswordGame","play":{PASS},"fuzz":{},"list":{}}}"#,
                late_board(&racks),
                infer::FUZZ,
                u32::MAX
            )))
            .unwrap(),
        );
        let handle = answer["handle"].clone();
        // no leaves: each tile's held is its prior, and with three tiles
        // unseen and the bag empty the rack holds them all, A, T and E for
        // certain
        let tiles = (0..27)
            .map(|tile| {
                let p = if [A, T, E].contains(&tile) { 1.0 } else { 0.0 };
                serde_json::json!({"held": p, "prior": p})
            })
            .collect::<Vec<_>>();
        assert_eq!(
            answer,
            serde_json::json!({"handle": handle, "count": 0, "leaves": [], "tiles": tiles})
        );
        do_infer_free(handle.as_u64().unwrap() as u32).unwrap();
    }

    // a pass infers no leaves unless weigh_passes asks for them
    #[test]
    fn a_pass_infers_leaves_only_with_weigh_passes() {
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer-pass");
        let count = |more: &str| {
            let answer = report(
                &do_infer(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-infer-pass","leave":"noleave","rules":"CrosswordGame","play":{PASS},"fuzz":{},"list":0{more}}}"#,
                    cat_board(),
                    infer::FUZZ
                ))
                .unwrap(),
            );
            do_infer_free(answer["handle"].as_u64().unwrap() as u32).unwrap();
            answer["count"].as_u64().unwrap()
        };
        assert_eq!(count(r#","weigh_passes":false"#), 0);
        assert!(count(r#","weigh_passes":true"#) > 0);
    }

    // a sim given an inference's handle deals its opponent one of its leaves
    // each iteration, as one given the same leaves as a list does, and keeps
    // them once the handle is freed; sim_set takes a handle too. The handle
    // goes with neither known tiles nor kept leaves, and its leaves must fit
    // what the sim's opponent may hold
    #[test]
    fn a_sim_deals_its_opponent_one_of_an_inferences_leaves() {
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer-sim");
        let inferred = || {
            let answer = report(
                &do_infer(&infer_request(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-infer-sim","leave":"noleave","rules":"CrosswordGame","play":{CATS},"fuzz":{}}}"#,
                    cat_board(),
                    infer::FUZZ
                )))
                .unwrap(),
            );
            assert!(answer["count"].as_u64().unwrap() > 0);
            answer["handle"].as_u64().unwrap() as u32
        };
        // the opponent's rack on each of these iterations
        let dealt = |sim: u32, iterations: std::ops::RangeInclusive<u64>| {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&sim).unwrap();
            (iterations.map(|iteration| {
                sim.simmer.restore_prepared(&sim.pristine);
                sim.simmer.reseed(iteration_seed(sim.seed, iteration));
                sim.simmer
                    .prepare_iteration(Some(move_picker::stratum_at(sim.seed, iteration)))
                    .unwrap();
                sim.simmer.prepared_state().players[1].rack.clone()
            }))
            .collect::<Vec<_>>()
        };
        let handle = inferred();
        let leaves = INFERENCES.lock().unwrap().live[&handle].leaves.clone();
        let from_handle = sim_of(
            "tiny-infer-sim",
            &cat_board(),
            &format!(r#","inferred":{handle}"#),
        );
        do_infer_free(handle).unwrap();
        // the sim and this test share the leaves; none were copied
        assert_eq!(std::sync::Arc::strong_count(&leaves), 2);
        let listed = (0..leaves.len())
            .map(|i| (leaves.leave(i).to_vec(), leaves.weight(i)))
            .collect::<Vec<_>>();
        let from_list = sim_of("tiny-infer-sim", &cat_board(), "");
        let plain = dealt(from_list, 1..=20);
        {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&from_list).unwrap();
            sim.simmer
                .prepare(
                    &sim.game_config,
                    &sim.pristine,
                    &simmer::SimChoices {
                        num_sim_plies: sim.plies.unwrap_or(usize::MAX),
                        report_win_prob: true,
                        kept_leaves: &[],
                        packed: &[simmer::KeptLeaves::listed(1, &listed)],
                        opponents_pass: false,
                    },
                )
                .unwrap();
        }
        let racks = dealt(from_handle, 1..=20);
        assert_eq!(dealt(from_list, 1..=20), racks);
        assert_ne!(plain, racks);
        // sim_set takes a handle: a sim with none then deals as one made with
        // it
        let again = inferred();
        let set = sim_of("tiny-infer-sim", &cat_board(), "");
        do_sim_set(set, &format!(r#"{{"inferred":{again}}}"#)).unwrap();
        assert_eq!(dealt(set, 1..=20), racks);
        for sim in [from_handle, from_list, set] {
            do_sim_free(sim).unwrap();
        }

        let err = do_sim_set(from_handle, &format!(r#"{{"inferred":{again}}}"#)).unwrap_err();
        assert!(err.starts_with("sim "), "{err}");
        let both = do_sim_new(&sim_new_request(&format!(
            r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-infer-sim","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4,"known":[{E}],"inferred":{again}}}"#,
            cat_board()
        )))
        .unwrap();
        do_sim_free(both).unwrap();
        for (more, said) in [
            (format!(r#","inferred":{handle}"#), "inferred: inference "),
            (
                format!(r#","kept":[{{"tiles":[0],"weight":1}}],"inferred":{again}"#),
                "kept, inferred",
            ),
        ] {
            let err = do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-infer-sim","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4{more}}}"#,
                cat_board()
            )))
            .unwrap_err();
            assert!(err.starts_with(said), "{err}");
        }
        // a mover holding both blanks leaves the opponent none to keep
        let err = do_sim_new(&sim_new_request(&format!(
            r#"{{"rack":[0,0,{S},{E},{A},{T}],"board":{},"lexicon":"tiny-infer-sim","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4,"inferred":{again}}}"#,
            cat_board()
        )))
        .unwrap_err();
        assert!(err.contains("is not all among the tiles unseen"), "{err}");
        do_infer_free(again).unwrap();
    }

    // an exchange's inference holds the racks its mover may hold now, each
    // whole (the draw came before the tiles thrown back went in): a sim given
    // its handle deals the opponent one of them each iteration, nothing dealt
    // from the tiles unseen; infer's tiles are those racks' chances; exported
    // and imported they deal the same, and bytes that do not add up are
    // refused; with a known tile, only racks holding it are dealt; threats
    // weigh each of them whole
    #[test]
    fn an_exchanges_inference_deals_its_mover_whole_racks() {
        const B: u8 = 2;
        const D: u8 = 4;
        const F: u8 = 6;
        const G: u8 = 7;
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer-exchange");
        let rack = [S, E, A, T];
        let others = [B, B, D, D, D, F, F, G, G, G, E, E, S, S, T, T];
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        let board = late_board(&racks);
        let exchange = r#"{"action":"exchange","tiles":[0,0,0]}"#;
        let answer = report(
            &do_infer(&infer_request(&format!(
                r#"{{"rack":{rack:?},"board":{board},"lexicon":"tiny-infer-exchange","leave":"noleave","rules":"CrosswordGame","play":{exchange},"fuzz":{}}}"#,
                infer::FUZZ
            )))
            .unwrap(),
        );
        let handle = answer["handle"].as_u64().unwrap() as u32;
        let inferred = INFERENCES.lock().unwrap().live[&handle].clone();
        let whole = inferred.racks.clone().unwrap();
        let tiles_of = |counts: &[u8]| {
            (0u8..)
                .zip(counts)
                .flat_map(|(tile, &count)| std::iter::repeat_n(tile, count as usize))
                .collect::<Vec<_>>()
        };
        let mut held_racks = std::collections::HashSet::new();
        let mut held = vec![0.0; whole.num_letters()];
        let mut total = 0.0;
        whole.each_rack(|_, counts, weight| {
            held_racks.insert(tiles_of(counts));
            total += weight;
            for (held, &count) in held.iter_mut().zip(counts) {
                if count > 0 {
                    *held += weight;
                }
            }
        });
        assert!(held_racks.len() > 1);
        for (tile, held) in held.iter().enumerate() {
            assert_near(&answer["tiles"][tile]["held"], held / total);
        }
        let sim_with = |more: &str| {
            do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":{rack:?},"board":{board},"lexicon":"tiny-infer-exchange","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"seed":7,"plies":2{more}}}"#
            )))
            .unwrap()
        };
        // the opponent's rack on each of these iterations
        let dealt = |sim: u32, iterations: std::ops::RangeInclusive<u64>| {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&sim).unwrap();
            (iterations.map(|iteration| {
                sim.simmer.restore_prepared(&sim.pristine);
                sim.simmer.reseed(iteration_seed(sim.seed, iteration));
                sim.simmer
                    .prepare_iteration(Some(move_picker::stratum_at(sim.seed, iteration)))
                    .unwrap();
                let mut rack = sim.simmer.prepared_state().players[1].rack.clone();
                rack.sort_unstable();
                rack
            }))
            .collect::<Vec<_>>()
        };
        let from_handle = sim_with(&format!(r#","inferred":{handle}"#));
        let racks_dealt = dealt(from_handle, 1..=40);
        assert!(
            racks_dealt
                .iter()
                .all(|dealt| dealt.len() == 7 && held_racks.contains(dealt))
        );
        assert!(racks_dealt.iter().any(|dealt| *dealt != racks_dealt[0]));
        // exported and imported: the same racks, the same deal
        let bytes = do_infer_export(handle).unwrap();
        let again = do_infer_import(&bytes).unwrap();
        let imported = INFERENCES.lock().unwrap().live[&again]
            .racks
            .clone()
            .unwrap();
        assert_eq!(
            imported
                .weights()
                .iter()
                .map(|w| w.to_bits())
                .collect::<Vec<_>>(),
            whole
                .weights()
                .iter()
                .map(|w| w.to_bits())
                .collect::<Vec<_>>()
        );
        assert_eq!(imported.pool(), whole.pool());
        let from_import = sim_with(&format!(r#","inferred":{again}"#));
        assert_eq!(dealt(from_import, 1..=40), racks_dealt);
        let mut cut = bytes.clone();
        cut.pop();
        let tagged = (bytes.len() - whole.weights().len() * 8 - 7 - whole.pool().len())..;
        let mut other_tag = bytes.clone();
        other_tag[tagged.start] = 2;
        for bad in [cut, other_tag] {
            let err = do_infer_import(&bad).unwrap_err();
            assert!(err.contains("do not add up"), "{err}");
        }
        // a known tile: every rack dealt holds it
        let known = sim_with(&format!(r#","known":[{B}],"inferred":{handle}"#));
        let known_dealt = dealt(known, 1..=40);
        assert!(
            known_dealt
                .iter()
                .all(|dealt| dealt.len() == 7 && dealt.contains(&B) && held_racks.contains(dealt))
        );
        // threats weigh each rack whole: as many racks as the inference holds
        let threats = serde_json::from_str::<serde_json::Value>(
            &do_threats(
                &threats_request(&format!(
                    r#"{{"rack":{rack:?},"board":{board},"lexicon":"tiny-infer-exchange","rules":"CrosswordGame","inferred":{handle}}}"#
                )),
                || 0.0,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(threats["racks"], held_racks.len());
        for sim in [from_handle, from_import, known] {
            do_sim_free(sim).unwrap();
        }
        do_infer_free(handle).unwrap();
        do_infer_free(again).unwrap();
    }

    // a sim given kept leaves deals its opponent one of them each iteration,
    // chosen by weight, as sim_set does too; known and kept do not go together
    #[test]
    fn a_sim_deals_its_opponent_one_of_its_kept_leaves() {
        let kept =
            format!(r#""kept":[{{"tiles":[{E},{E}],"weight":3}},{{"tiles":[0],"weight":1}}]"#);
        let handle = sim_of("tiny-sim-kept", &cat_board(), &format!(",{kept}"));
        let dealt = |handle: u32, iterations: std::ops::RangeInclusive<u64>| {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&handle).unwrap();
            let mut counts = [0, 0];
            for iteration in iterations {
                sim.simmer.restore_prepared(&sim.pristine);
                sim.simmer.reseed(iteration_seed(sim.seed, iteration));
                sim.simmer
                    .prepare_iteration(Some(move_picker::stratum_at(sim.seed, iteration)))
                    .unwrap();
                let rack = &sim.simmer.prepared_state().players[1].rack;
                let es = rack.iter().filter(|&&t| t == E).count() >= 2;
                let blank = rack.contains(&0);
                assert!(es || blank, "{rack:?}");
                counts[0] += es as u32;
                counts[1] += blank as u32;
            }
            counts
        };
        let counts = dealt(handle, 1..=40);
        assert!(counts[0] > 0 && counts[1] > 0, "{counts:?}");
        // sim_set to the blank alone, the E's weighing nothing
        do_sim_set(
            handle,
            &format!(r#"{{"kept":[{{"tiles":[{E},{E}],"weight":0}},{{"tiles":[0],"weight":1}}]}}"#),
        )
        .unwrap();
        assert_eq!(dealt(handle, 41..=60)[1], 20);
        do_sim_free(handle).unwrap();

        tiny_lexicon("tiny-sim-kept-bad");
        for (more, said) in [
            (
                String::from(r#","kept":[{"tiles":[0],"weight":-1}]"#),
                "kept[0]: weight",
            ),
            (
                r#","kept":[{"tiles":[0,0,0],"weight":1}]"#.into(),
                "kept[0]: ",
            ),
            (
                r#","kept":[{"tiles":[0],"weight":0}]"#.into(),
                "kept: weights",
            ),
            (
                r#","kept":[{"tiles":[0],"weight":1e308},{"tiles":[0],"weight":1e308}]"#.into(),
                "kept: weights",
            ),
        ] {
            let err = do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-kept-bad","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4{more}}}"#,
                cat_board()
            )))
            .unwrap_err();
            assert!(err.starts_with(said), "{err}");
        }
    }

    #[test]
    fn a_sim_steps_until_its_time_is_up() {
        let sim = cat_sim("tiny-sim-clock");
        // the clock reads 0, 1, 2, ... a call: the deadline is 0 + 6.5, and
        // the reads before iterations and their second rollouts read 1 to 6,
        // then 7
        let clock = std::cell::Cell::new(0.0);
        let now = || {
            let t = clock.get();
            clock.set(t + 1.0);
            t
        };
        let answer = report(
            &do_sim_step(
                sim,
                &sim_step_request(r#"{"ms":6.5,"prune":false}"#),
                now,
                no_time,
            )
            .unwrap(),
        );
        assert_eq!(answer["stepped"], 3);
        // iterations bound it too, whichever ends first
        let answer = report(
            &do_sim_step(
                sim,
                &sim_step_request(r#"{"ms":1000,"iterations":2,"prune":false}"#),
                now,
                no_time,
            )
            .unwrap(),
        );
        assert_eq!(answer["stepped"], 2);
        assert!(
            do_sim_step(
                sim,
                &sim_step_request(r#"{"ms":-1,"prune":false}"#),
                now,
                no_time
            )
            .is_err()
        );
        do_sim_free(sim).unwrap();
    }

    // scores are points: a thousand of them ahead wins, behind loses; and a
    // sim must be told them
    #[test]
    fn a_sims_scores_are_points() {
        tiny_lexicon("tiny-sim-scores");
        let sim_new = |scores: &str| {
            do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-scores","leave":"noleave","rules":"CrosswordGame","turn":0,"zero_turns":0,"pass_turns":0,"plies":4,"seed":7{scores}}}"#,
                cat_board()
            )))
        };
        for (scores, ahead) in [
            (r#","scores":[1000,0]"#, true),
            (r#","scores":[0,1000]"#, false),
        ] {
            let sim = sim_new(scores).unwrap();
            do_sim_add(sim, &format!("[{PASS}]")).unwrap();
            let answer = step(sim, r#"{"iterations":4,"prune":false}"#);
            let win = answer["candidates"][0]["win"]["mean"].as_f64().unwrap();
            assert!(
                if ahead { win > 0.999 } else { win < 0.001 },
                "{scores}: {win}"
            );
            do_sim_free(sim).unwrap();
        }
        // past what millipoints can hold: refused
        assert!(sim_new(r#","scores":[2147484,0]"#).is_err());
        // the plies may be null but not left out
        let req = |plies: &str| {
            sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-scores","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0{plies}}}"#,
                cat_board()
            ))
        };
        let err = do_sim_new(&req("")).unwrap_err();
        assert!(err.contains("missing field `plies`"), "{err}");
        do_sim_free(do_sim_new(&req(r#","plies":null"#)).unwrap()).unwrap();
    }

    // stitched_z is wolges's at whole iterations from 1 and an alpha between 0
    // and 1, and refuses anything else
    #[test]
    fn stitched_z_is_wolges_own_within_its_bounds() {
        for (iterations, alpha) in [(1.0, 0.05), (1000.0, 0.05), (87057.0, 0.01), (1e15, 0.5)] {
            assert_eq!(
                do_stitched_z(iterations, alpha).unwrap(),
                move_picker::stitched_z(iterations as u64, alpha)
            );
        }
        for (iterations, alpha) in [
            (0.0, 0.05),
            (1.5, 0.05),
            (f64::NAN, 0.05),
            (f64::INFINITY, 0.05),
            (u64::MAX as f64, 0.05),
            (16.0, 0.0),
            (16.0, 1.0),
            (16.0, -0.5),
            (16.0, f64::NAN),
        ] {
            assert!(
                do_stitched_z(iterations, alpha).is_err(),
                "{iterations} {alpha}"
            );
        }
    }

    // a sim's spread and leaves are its equity's two parts: on every rollout
    // they sum to it, so their means do too, a lead at the start counted in
    // neither; with a table that values leaves, its leaves are not all 0
    #[test]
    fn a_sims_spread_and_leaves_sum_to_its_equity() {
        tiny_lexicon("tiny-sim-parts");
        // a leave table of one tile each, in the graph's sorted order
        let leaves: [(&[u8], f32); 5] = [
            (&[A], 1.5),
            (&[C], -2.0),
            (&[E], 3.25),
            (&[S], 8.0),
            (&[T], 0.75),
        ];
        let words = leaves
            .iter()
            .map(|&(tiles, _)| tiles.into())
            .collect::<Vec<bites::Bites>>();
        let graph = build::build(
            build::BuildContent::DawgOnly,
            build::BuildLayout::Wolges,
            build::BuildOrder::Sorted,
            &words,
        )
        .unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&((graph.len() / 4) as u32).to_le_bytes());
        bytes.extend_from_slice(&graph);
        bytes.extend_from_slice(&(leaves.len() as u32).to_le_bytes());
        for &(_, value) in &leaves {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        let table = Klv::from_reader::<kwg::Node22>(bytes.len(), |at, piece| {
            piece.copy_from_slice(&bytes[at..at + piece.len()])
        })
        .unwrap();
        cache_klv(
            "tiny-sim-parts-leaves".into(),
            CachedKlv::new(table).unwrap(),
        )
        .unwrap();
        let sim = do_sim_new(&sim_new_request(&format!(
            r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-parts","leave":"tiny-sim-parts-leaves","rules":"CrosswordGame","scores":[100,40],"turn":0,"zero_turns":0,"pass_turns":0,"plies":2,"seed":7}}"#,
            cat_board()
        )))
        .unwrap();
        do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
        let answer = step(sim, r#"{"iterations":32,"prune":false}"#);
        let candidates = answer["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 2);
        let mut valued = 0;
        for candidate in candidates {
            let mean = |field: &str| candidate[field]["mean"].as_f64().unwrap();
            let (equity, spread, leaves) = (mean("equity"), mean("spread"), mean("leaves"));
            assert!(
                (spread + leaves - equity).abs() < 1e-9,
                "{spread} + {leaves} against {equity}"
            );
            valued += (leaves != 0.0) as usize;
        }
        assert!(valued > 0, "every candidate's leaves 0");
        do_sim_free(sim).unwrap();
    }

    // a sim knows the passes in a row so far: under German rules, where four
    // passes in a row end the game, after three a pass ends it at once, and no
    // ply follows
    #[test]
    fn a_sims_passes_so_far_can_end_its_game() {
        tiny_lexicon("tiny-sim-passes");
        let plies_reached = |pass_turns: u16| {
            let sim = do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-passes","leave":"noleave","rules":"CrosswordGame/german","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":{pass_turns},"plies":4,"seed":7}}"#,
                cat_board()
            )))
            .unwrap();
            do_sim_add(sim, &format!("[{PASS}]")).unwrap();
            let answer = step(sim, r#"{"iterations":4,"prune":false}"#);
            do_sim_free(sim).unwrap();
            answer["candidates"][0]["plies"][0]["n"].as_u64().unwrap()
        };
        assert_eq!(plies_reached(0), 4);
        assert_eq!(plies_reached(3), 0);
    }

    // near the end the others are dealt what is left: here the two blanks, the
    // board holding every other tile but the rack
    #[test]
    fn a_sims_others_hold_what_is_left_by_default() {
        tiny_lexicon("tiny-sim-late");
        let Tables { game_config, .. } =
            tables("tiny-sim-late", "noleave", "CrosswordGame").unwrap();
        let alphabet = game_config.alphabet();
        let mut left = (0..alphabet.len())
            .map(|tile| alphabet.freq(tile))
            .collect::<Vec<_>>();
        for tile in [S, E, A, T] {
            left[tile as usize] -= 1;
        }
        let mut board = vec![vec![0i8; 15]; 15];
        let mut squares = board.iter_mut().flatten();
        for (tile, &count) in left.iter().enumerate().skip(1) {
            for _ in 0..count {
                *squares.next().unwrap() = tile as i8;
            }
        }
        let sim = sim_of("tiny-sim-late", &serde_json::to_string(&board).unwrap(), "");
        do_sim_add(sim, &format!("[{PASS}]")).unwrap();
        let answer = step(sim, r#"{"iterations":2,"prune":false}"#);
        assert_eq!(answer["stepped"], 2);
        do_sim_free(sim).unwrap();
    }

    #[test]
    fn a_sim_with_a_full_bag_rolls_out_on_the_whole_lexicon() {
        let sim = sim_of("tiny-sim-whole", &cat_board(), "");
        let Tables { kwg, .. } = tables("tiny-sim-whole", "noleave", "CrosswordGame").unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &SIMS.lock().unwrap().live[&sim].kwg,
            &kwg
        ));
        do_sim_free(sim).unwrap();
    }

    #[test]
    fn a_graph_pruned_in_kept_nodes_is_the_graph_pruned_anew() {
        tiny_lexicon("tiny-pruned-again");
        let Tables {
            game_config, kwg, ..
        } = tables("tiny-pruned-again", "noleave", "CrosswordGame").unwrap();
        let fields = |graph: &Kwg| {
            (graph.0.iter())
                .map(|node| {
                    use kwg::Node;
                    (node.tile(), node.accepts(), node.is_end(), node.arc_index())
                })
                .collect::<Vec<_>>()
        };
        // each graph pruned with nothing kept
        let anew = |board_tiles: &[u8]| {
            let mut words = Vec::<bites::Bites>::new();
            movegen::KurniaMoveGenerator::<u32, false, false>::try_new(&game_config)
                .unwrap()
                .gen_remaining_words(
                    &movegen::BoardSnapshot::new(
                        board_tiles,
                        &game_config,
                        &movegen::Vocab::bare(&kwg.kwg),
                        &Klv::empty().unwrap(),
                    ),
                    |word: &[u8]| words.push(word.into()),
                )
                .unwrap();
            fields(
                &Kwg::from_bytes_alloc(&build::build_for_game(&game_config, &words).unwrap())
                    .unwrap(),
            )
        };
        let dim = game_config.board_layout().dim();
        let board_with = |row: usize, word: &[u8]| {
            let mut board_tiles = vec![0u8; dim.rows as usize * dim.cols as usize];
            let at = row * dim.cols as usize + 5;
            board_tiles[at..at + word.len()].copy_from_slice(word);
            board_tiles
        };
        let boards = [
            board_with(7, &[C, A, T]),
            board_with(3, &[A, T]),
            vec![0u8; dim.rows as usize * dim.cols as usize],
            board_with(7, &[C, A, T, S]),
        ];
        // late graphs, each pruned again in the one held, on boards that do
        // not only add tiles to the board before
        forget_late_kwg("tiny-pruned-again").unwrap();
        for board_tiles in &boards {
            let late = late_kwg(
                "tiny-pruned-again",
                "CrosswordGame",
                &game_config,
                board_tiles,
                &kwg,
            )
            .unwrap();
            assert!(fields(&late.kwg) == anew(board_tiles));
        }
        forget_late_kwg("tiny-pruned-again").unwrap();
        // graphs pruned one after another
        for board_tiles in &boards {
            let graph = pruned_kwg(&game_config, board_tiles, &kwg).unwrap();
            assert!(fields(&graph) == anew(board_tiles));
        }
    }

    // a late sim under a cap it never reaches steps as one with none; under
    // one smaller than the tests hold (1 MiB) its late graph is the lexicon's
    // own and a step stops at once, out of memory; a cap of 0 is refused
    #[test]
    fn a_sim_under_a_cap_steps_as_one_without_or_is_out_of_memory() {
        let lexicon = "tiny-sim-capped";
        tiny_lexicon(lexicon);
        let Tables { game_config, .. } = tables(lexicon, "noleave", "CrosswordGame").unwrap();
        let board = serde_json::to_string(&all_but_seat_board(&game_config)).unwrap();
        let answer = |more: &str| {
            let sim = sim_of(lexicon, &board, more);
            do_sim_add(sim, &format!("[{PASS}]")).unwrap();
            let answer = step(sim, r#"{"iterations":8,"prune":false}"#);
            do_sim_free(sim).unwrap();
            answer
        };
        let free = answer("");
        assert_eq!(answer(r#","max_memory_mb":4096"#), free);
        // more held than the cap, whatever other tests hold
        let kept = std::hint::black_box(vec![1u8; 2 << 20]);
        let tight = answer(r#","max_memory_mb":1"#);
        drop(kept);
        assert_eq!(tight["out_of_memory"], true, "{tight}");
        assert_eq!(tight["stepped"], 0, "{tight}");
        let none = answer(r#","max_memory_mb":0"#);
        assert_eq!(none["out_of_memory"], true, "{none}");
        assert_eq!(none["stepped"], 0, "{none}");
    }

    #[test]
    fn a_sim_rolls_out_on_the_words_its_board_can_still_take() {
        tiny_lexicon("tiny-sim-pruned");
        let Tables {
            game_config, kwg, ..
        } = tables("tiny-sim-pruned", "noleave", "CrosswordGame").unwrap();
        let board = all_but_seat_board(&game_config);
        let mut kibitzer = kibitzer::Kibitzer::new();
        kibitzer
            .prepare(&game_config, &[S, E, A, T], &board)
            .unwrap();
        let board_tiles = &kibitzer.board_tiles;
        let mut remaining = Vec::<bites::Bites>::new();
        movegen::KurniaMoveGenerator::<u32, false, false>::try_new(&game_config)
            .unwrap()
            .gen_remaining_words(
                &movegen::BoardSnapshot::new(
                    board_tiles,
                    &game_config,
                    &movegen::Vocab::bare(&kwg.kwg),
                    &Klv::empty().unwrap(),
                ),
                |word: &[u8]| remaining.push(word.into()),
            )
            .unwrap();
        let has_word = |graph: &Kwg, word: &[u8]| {
            let mut p = 0;
            for &tile in word {
                p = graph.seek(p, tile);
                if p < 0 {
                    return false;
                }
            }
            graph.node(p).is_ok_and(kwg::Node::accepts)
        };
        let sim = sim_of(
            "tiny-sim-pruned",
            &serde_json::to_string(&board).unwrap(),
            "",
        );
        do_sim_add(sim, &format!("[{PASS}]")).unwrap();
        let answer = step(sim, r#"{"iterations":2,"prune":false}"#);
        assert_eq!(answer["stepped"], 2);
        assert_eq!(answer["candidates"].as_array().unwrap().len(), 1);
        let sims = SIMS.lock().unwrap();
        let graph = &sims.live[&sim].kwg.kwg;
        let words = [
            &[A, T][..],
            &[C, A, T],
            &[C, A, T, S],
            &[E, A, T],
            &[S, E, A, T],
            &[S, E, T],
        ];
        for word in words {
            assert!(has_word(&kwg.kwg, word));
            assert_eq!(
                has_word(graph, word),
                remaining.iter().any(|w| w[..] == *word),
                "{word:?}"
            );
        }
        assert!(words.iter().any(|&word| !has_word(graph, word)));
        drop(sims);
        do_sim_free(sim).unwrap();
    }

    // every tile but SEAT's laid square by square from the top left, C first
    // and the blanks as A, so that a sim's bag is empty and its graph pruned
    fn all_but_seat_board(game_config: &game_config::GameConfig) -> Vec<Vec<i8>> {
        let alphabet = game_config.alphabet();
        let mut left = (0..alphabet.len())
            .map(|tile| alphabet.freq(tile))
            .collect::<Vec<_>>();
        for tile in [S, E, A, T] {
            left[tile as usize] -= 1;
        }
        let mut board = vec![vec![0i8; 15]; 15];
        let mut squares = board.iter_mut().flatten();
        let tiles = std::iter::once(C).chain((1..alphabet.len()).filter(|&tile| tile != C));
        for tile in tiles {
            for _ in 0..left[tile as usize] {
                *squares.next().unwrap() = tile as i8;
            }
        }
        for _ in 0..left[0] {
            *squares.next().unwrap() = -(A as i8);
        }
        board
    }

    // a sim's late graph is held for the very board it was pruned for, and a
    // board with tiles added since is pruned for anew from the lexicon's own:
    // the tiles added may be a phoney left standing, beside which a valid move
    // makes a word the graph held dropped
    #[test]
    fn a_sim_on_a_board_with_tiles_added_prunes_its_graph_anew() {
        const D: u8 = 4;
        const O: u8 = 15;
        const Q: u8 = 17;
        do_this_on_startup().unwrap();
        let mut words = [&[C, A, T][..], &[C, O, D]]
            .iter()
            .map(|&word| word.into())
            .collect::<Vec<bites::Bites>>();
        words.sort_unstable();
        let bytes = build::build(
            build::BuildContent::Gaddawg,
            build::BuildLayout::Wolges,
            build::BuildOrder::Sorted,
            &words,
        )
        .unwrap();
        let graph = Kwg::from_reader::<kwg::Node22>(bytes.len(), |at, piece| {
            piece.copy_from_slice(&bytes[at..at + piece.len()])
        })
        .unwrap();
        CACHED_KWG
            .write()
            .unwrap()
            .insert("tiny-sim-added".into(), CachedKwg::new(graph).into());
        let Tables {
            game_config, kwg, ..
        } = tables("tiny-sim-added", "noleave", "CrosswordGame").unwrap();
        let fields = |graph: &Kwg| {
            (graph.0.iter())
                .map(|node| {
                    use kwg::Node;
                    (node.tile(), node.accepts(), node.is_end(), node.arc_index())
                })
                .collect::<Vec<_>>()
        };
        let anew =
            |board_tiles: &[u8]| fields(&pruned_kwg(&game_config, board_tiles, &kwg).unwrap());
        // CAT across row 7 from column 5 and a Q under its A, the other C and
        // both blanks far off; then an O under its C, a phoney (OQ no word),
        // beside which D makes COD down, a word the board before could not
        // take
        let cols = game_config.board_layout().dim().cols as usize;
        let mut fewer = vec![0u8; game_config.board_layout().dim().rows as usize * cols];
        for (at, tile) in [
            (7 * cols + 5, C),
            (7 * cols + 6, A),
            (7 * cols + 7, T),
            (8 * cols + 6, Q),
            (14 * cols, C),
            (14 * cols + 2, 0x81),
            (14 * cols + 4, 0x81),
        ] {
            fewer[at] = tile;
        }
        let mut more = fewer.clone();
        more[8 * cols + 5] = O;
        assert!(anew(&fewer) != anew(&more));
        let late = |board_tiles: &[u8]| {
            late_kwg(
                "tiny-sim-added",
                "CrosswordGame",
                &game_config,
                board_tiles,
                &kwg,
            )
            .unwrap()
        };
        forget_late_kwg("tiny-sim-added").unwrap();
        let first = late(&fewer);
        let again = late(&fewer);
        assert!(std::sync::Arc::ptr_eq(&first, &again));
        drop((first, again));
        let added = late(&more);
        assert!(fields(&added.kwg) == anew(&more));
        forget_late_kwg("tiny-sim-added").unwrap();
    }

    // the tiles known to be on the opponent's rack are on it every iteration
    #[test]
    fn a_sims_known_tiles_are_on_the_opponents_rack() {
        let handle = sim_of(
            "tiny-sim-known",
            &cat_board(),
            &format!(r#","known":[{E},{E},0]"#),
        );
        {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&handle).unwrap();
            for iteration in 1..=20 {
                sim.simmer.restore_prepared(&sim.pristine);
                sim.simmer.reseed(iteration_seed(sim.seed, iteration));
                sim.simmer
                    .prepare_iteration(Some(move_picker::stratum_at(sim.seed, iteration)))
                    .unwrap();
                let rack = &sim.simmer.prepared_state().players[1].rack;
                assert_eq!(rack.len(), 7);
                for (tile, count) in [(E, 2), (0, 1)] {
                    assert!(
                        rack.iter().filter(|&&t| t == tile).count() >= count,
                        "{rack:?}"
                    );
                }
            }
        }
        do_sim_free(handle).unwrap();
        // more than the opponent holds, or more than are unseen: refused
        tiny_lexicon("tiny-sim-known-bad");
        for known in ["[5,5,5,5,5,5,5,5]", "[0,0,0]"] {
            let err = do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-known-bad","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4,"known":{known}}}"#,
                cat_board()
            )))
            .unwrap_err();
            assert!(err.starts_with("known: "), "{err}");
        }
    }

    #[test]
    fn a_three_player_sim_takes_what_the_next_player_holds_alone() {
        alone("tests::a_three_player_sim_takes_what_the_next_player_holds");
    }

    // its rules join the cached rules names, which the rules names test counts
    #[test]
    #[ignore = "run alone by a_three_player_sim_takes_what_the_next_player_holds_alone"]
    fn a_three_player_sim_takes_what_the_next_player_holds() {
        do_this_on_startup().unwrap();
        let mut game_config = game_config::make_english_game_config();
        let game_config::GameConfig::Static(rules) = &mut game_config;
        rules.num_players = 3;
        CACHED_GAME_CONFIG.write().unwrap().insert(
            "three-players".into(),
            CachedRules::new(game_config).unwrap().into(),
        );
        tiny_lexicon("tiny-sim-known-three");
        let request = |more: &str| {
            sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-known-three","leave":"noleave","rules":"three-players","scores":[0,0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":2,"seed":7{more}}}"#,
                cat_board()
            ))
        };
        let handle = do_sim_new(&request(&format!(r#","known":[{E},{E},0]"#))).unwrap();
        {
            let mut sims = SIMS.lock().unwrap();
            let sim = sims.live.get_mut(&handle).unwrap();
            for iteration in 1..=20 {
                sim.simmer.restore_prepared(&sim.pristine);
                sim.simmer.reseed(iteration_seed(sim.seed, iteration));
                sim.simmer
                    .prepare_iteration(Some(move_picker::stratum_at(sim.seed, iteration)))
                    .unwrap();
                let rack = &sim.simmer.prepared_state().players[1].rack;
                for (tile, count) in [(E, 2), (0, 1)] {
                    assert!(
                        rack.iter().filter(|&&t| t == tile).count() >= count,
                        "{rack:?}"
                    );
                }
            }
        }
        do_sim_free(handle).unwrap();
        let kept = format!(r#","kept":[{{"tiles":[{E}],"weight":1}}]"#);
        do_sim_free(do_sim_new(&request(&kept)).unwrap()).unwrap();
        let inference = {
            let _one = one_infer_test();
            let answer = report(
                &do_infer(&infer_request(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-known-three","leave":"noleave","rules":"CrosswordGame","play":{CATS},"fuzz":{}}}"#,
                    cat_board(),
                    infer::FUZZ
                )))
                .unwrap(),
            );
            assert!(answer["count"].as_u64().unwrap() > 0);
            answer["handle"].as_u64().unwrap() as u32
        };
        let inferred = format!(r#","inferred":{inference}"#);
        do_sim_free(do_sim_new(&request(&inferred)).unwrap()).unwrap();
        do_infer_free(inference).unwrap();
    }

    #[test]
    fn candidates_join_pause_resume_and_leave_between_steps() {
        let sim = cat_sim("tiny-sim-change");
        step(sim, r#"{"iterations":4,"prune":false}"#);
        // AT joins; CATS is in already, and stays as it stands
        let answer = report(&do_sim_add(sim, &format!("[{AT},{CATS}]")).unwrap());
        assert_eq!(answer[0]["was"], "absent");
        assert_eq!(answer[1]["was"], "running");
        // a play as analyze lists one: its score recounted, its static equity
        assert_eq!(answer[1]["play"]["score"], 6);
        assert!(answer[1]["play"]["equity"].is_number());
        assert_eq!(
            ns(&step(sim, r#"{"iterations":1,"prune":false}"#)),
            [5, 5, 1]
        );

        // a play the rack cannot make refuses the whole change, naming it, and
        // nothing joins
        let off = r#"{"action":"play","down":true,"lane":8,"idx":6,"word":[26,0],"bonus":0,"challenged_off":false}"#;
        let err = do_sim_add(sim, &format!("[{SCAT},{off}]")).unwrap_err();
        assert!(err.starts_with("plays[1]: "), "{err}");
        assert_eq!(
            ns(&step(sim, r#"{"iterations":0,"prune":false}"#)),
            [5, 5, 1]
        );

        // paused, a candidate keeps its rollouts and runs no more; resumed, it
        // runs again from the next iteration
        let answer = report(&do_sim_change(sim, &format!("[{PASS}]"), SimChange::Pause).unwrap());
        assert_eq!(answer[0]["was"], "running");
        let stepped = step(sim, r#"{"iterations":3,"prune":false}"#);
        assert_eq!(ns(&stepped), [8, 5, 4]);
        assert_eq!(states(&stepped), ["running", "paused", "running"]);
        do_sim_change(sim, &format!("[{PASS}]"), SimChange::Resume).unwrap();
        assert_eq!(
            ns(&step(sim, r#"{"iterations":1,"prune":false}"#)),
            [9, 6, 5]
        );

        // removed, a candidate's rollouts are forgotten, and added again it
        // starts anew; one not in the sim is left as it is
        let answer =
            report(&do_sim_change(sim, &format!("[{PASS},{PASS}]"), SimChange::Remove).unwrap());
        assert_eq!(
            (answer[0]["was"].clone(), answer[1]["was"].clone()),
            ("running".into(), "absent".into())
        );
        do_sim_add(sim, &format!("[{PASS}]")).unwrap();
        assert_eq!(
            ns(&step(sim, r#"{"iterations":1,"prune":false}"#)),
            [10, 6, 1]
        );
        do_sim_free(sim).unwrap();
    }

    // a sim takes what quackle's does: a phony, which stands as one no one
    // challenged would; a play with a challenge's bonus; a play challenged off
    // the board. That last scores nothing. It rolls out as a pass does but for
    // its turn. Each is a candidate of its own.
    #[test]
    fn a_sim_takes_a_phony_a_bonus_and_a_play_challenged_off() {
        let sim = cat_sim("tiny-sim-phony");
        // E below the T of CAT: TE down, a word the tiny lexicon lacks
        let te = r#"{"action":"play","down":true,"lane":8,"idx":7,"word":[0,5]"#;
        let (phony, plus5, off) = (
            format!(r#"{te},"bonus":0,"challenged_off":false}}"#),
            format!(r#"{te},"bonus":5,"challenged_off":false}}"#),
            format!(r#"{te},"bonus":0,"challenged_off":true}}"#),
        );
        let answer = report(&do_sim_add(sim, &format!("[{phony},{plus5},{off}]")).unwrap());
        for held in answer.as_array().unwrap() {
            assert_eq!(held["was"], "absent");
        }
        let score = answer[0]["play"]["score"].as_i64().unwrap();
        assert!(score > 0);
        assert_eq!(answer[1]["play"]["score"].as_i64().unwrap(), score + 5);
        assert_eq!(answer[2]["play"]["score"], 0);
        assert_eq!(answer[2]["challenged_off"], true);
        assert!(answer[0].get("challenged_off").is_none());
        // challenged off, it keeps the rack whole: a pass's static equity
        let pass = report(&do_sim_add(sim, &format!("[{PASS}]")).unwrap());
        assert_eq!(pass[0]["was"], "running");
        assert_eq!(answer[2]["play"]["equity"], pass[0]["play"]["equity"]);
        // a play challenged off scores nothing, so takes no bonus
        let both = format!(r#"{te},"bonus":5,"challenged_off":true}}"#);
        let err = do_sim_add(sim, &format!("[{both}]")).unwrap_err();
        assert!(err.starts_with("plays[0]: "), "{err}");

        // CATS, the pass, the phony, it with its bonus, it challenged off
        let stepped = step(sim, r#"{"iterations":6,"prune":false}"#);
        assert_eq!(ns(&stepped), [6, 6, 6, 6, 6]);
        let c = stepped["candidates"].as_array().unwrap();
        assert_eq!(c[4]["challenged_off"], true);
        // on the same draws, challenged off rolls out as the pass does
        assert_eq!(c[4]["plies"], c[1]["plies"]);
        assert_eq!(c[4]["equity"], c[1]["equity"]);
        // and the bonus is five more points of spread on every rollout
        let mean = |i: usize| c[i]["equity"]["mean"].as_f64().unwrap();
        assert!((mean(3) - mean(2) - 5.0).abs() < 1e-9, "{c:?}");

        // the flag is part of which candidate a play names
        let removed = report(&do_sim_change(sim, &format!("[{off}]"), SimChange::Remove).unwrap());
        assert_eq!(removed[0]["was"], "running");
        let left = step(sim, r#"{"iterations":0,"prune":false}"#);
        assert_eq!(ns(&left), [6, 6, 6, 6]);
        assert!(
            (left["candidates"].as_array().unwrap().iter())
                .all(|c| c.get("challenged_off").is_none())
        );
        do_sim_free(sim).unwrap();
    }

    // a one-tile play is one candidate whichever way it is written: held
    // across where its tile makes an across word, as wolges's scorer holds it
    #[test]
    fn a_one_tile_play_is_one_candidate_whichever_way_it_is_written() {
        // CAT, and an A below its C: a T right of that A makes AT across and,
        // under CAT's A, AT down
        let mut board = vec![vec![0i8; 15]; 15];
        board[7][6] = C as i8;
        board[7][7] = A as i8;
        board[7][8] = T as i8;
        board[8][6] = A as i8;
        let sim = sim_of(
            "tiny-sim-one-tile",
            &serde_json::to_string(&board).unwrap(),
            "",
        );
        let down = sim_play(&format!(
            r#"{{"action":"play","down":true,"lane":7,"idx":7,"word":[0,{T}]}}"#
        ));
        let across = sim_play(&format!(
            r#"{{"action":"play","down":false,"lane":8,"idx":6,"word":[0,{T}]}}"#
        ));
        let answer = report(&do_sim_add(sim, &format!("[{down},{across}]")).unwrap());
        assert_eq!(
            (answer[0]["was"].clone(), answer[1]["was"].clone()),
            ("absent".into(), "running".into())
        );
        assert_eq!(answer[0]["play"], answer[1]["play"]);
        assert_eq!(answer[0]["play"]["down"], false);
        do_sim_free(sim).unwrap();
    }

    // a candidate behind the leader on the draws they share is pruned at a
    // look and stepped no more; without pruning, every candidate runs on
    #[test]
    fn a_sim_prunes_what_is_behind_the_leader() {
        // the pass keeps the S that hooks CATS later, so it is behind by under
        // two points a draw, so by little in the chance to win, and it takes a
        // while to tell
        let sim = cat_sim("tiny-sim-prune");
        let answer = step(sim, &format!(r#"{{"iterations":256,{}}}"#, pruning(0.0)));
        assert_eq!(states(&answer), ["running", "pruned"]);
        let n = ns(&answer);
        assert_eq!(n[0], 256);
        assert!(
            n[1] < 256 && n[1].is_multiple_of(move_picker::PRUNE_CADENCE),
            "{n:?}"
        );
        // the caller's settings, not wolges's: looks every 3 iterations prune
        // the pass at a multiple of 3 that no look every 16 would have had,
        // and a z no difference reaches prunes nothing
        let settings = |every: u64, z: f64| {
            let sim = cat_sim("tiny-sim-prune");
            let answer = step(
                sim,
                &format!(
                    r#"{{"iterations":256,"prune":true,"prune_every":{every},"prune_z":{z:?},"prune_decided":0}}"#
                ),
            );
            do_sim_free(sim).unwrap();
            (states(&answer), ns(&answer))
        };
        let z = move_picker::paired_z(move_picker::DEFAULT_NUM_SIM_ITERS);
        let (states3, n3) = settings(3, z);
        assert_eq!(states3, ["running", "pruned"]);
        assert!(
            n3[1].is_multiple_of(3) && !n3[1].is_multiple_of(16),
            "{n3:?}"
        );
        assert_eq!(settings(16, 1000.0).0, ["running", "running"]);
        // a pruned candidate is resumed as a paused one is
        do_sim_change(sim, &format!("[{PASS}]"), SimChange::Resume).unwrap();
        assert_eq!(
            states(&step(sim, r#"{"iterations":1,"prune":false}"#)),
            ["running", "running"]
        );
        do_sim_free(sim).unwrap();
        let sim = cat_sim("tiny-sim-prune");
        let answer = step(sim, r#"{"iterations":64,"prune":false}"#);
        assert_eq!(states(&answer), ["running", "running"]);
        assert_eq!(ns(&answer), [64, 64]);
        // with nothing running, a step steps nothing
        do_sim_change(sim, &format!("[{CATS},{PASS}]"), SimChange::Pause).unwrap();
        assert_eq!(step(sim, r#"{"iterations":5,"prune":false}"#)["stepped"], 0);
        do_sim_free(sim).unwrap();
    }

    #[test]
    fn a_pinned_candidate_is_never_pruned_until_unpinned() {
        let sim = cat_sim("tiny-sim-prune");
        let pin = |change: CandidateChange| {
            let answer = do_sim_change(sim, &format!("[{PASS}]"), change).unwrap();
            serde_json::from_str::<serde_json::Value>(&answer).unwrap()[0]["was"].clone()
        };
        assert_eq!(pin(CandidateChange::Pin), "running");
        let answer = step(sim, &format!(r#"{{"iterations":256,{}}}"#, pruning(0.0)));
        assert_eq!(states(&answer), ["running", "running"]);
        assert_eq!(ns(&answer), [256, 256]);
        assert_eq!(answer["candidates"][1]["pinned"], true);
        assert_eq!(pin(CandidateChange::Unpin), "running");
        let answer = step(sim, &format!(r#"{{"iterations":256,{}}}"#, pruning(0.0)));
        assert_eq!(states(&answer), ["running", "pruned"]);
        assert!(answer["candidates"][1].get("pinned").is_none());
        assert_eq!(pin(CandidateChange::Pin), "pruned");
        let answer = step(sim, r#"{"iterations":1,"prune":false}"#);
        assert_eq!(states(&answer), ["running", "running"]);
        do_sim_free(sim).unwrap();
    }

    fn best_pruned_share(k: usize, budget: u64, decisions: u64) -> f64 {
        use rand::SeedableRng;
        let z = move_picker::paired_z(budget);
        let mut rng = wolges::simmer::DefaultRng::seed_from_u64(k as u64);
        let mut normal = || {
            let u: f64 = 1.0 - rand::RngExt::random::<f64>(&mut rng);
            let v: f64 = rand::RngExt::random::<f64>(&mut rng);
            (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
        };
        let mut best_pruned = 0u64;
        for _ in 0..decisions {
            let mut candidates = (0..k).map(|_| rolled(&[], &[])).collect::<Vec<_>>();
            for iter in 1..=budget {
                let shared = normal();
                for candidate in candidates.iter_mut() {
                    let value = if candidate.state == SimState::Running {
                        shared + normal()
                    } else {
                        f64::NAN
                    };
                    candidate.wins.push(value);
                    candidate.equities.push(value);
                    if !value.is_nan() {
                        candidate.win.update(value);
                        candidate.equity.update(value);
                    }
                }
                if iter % move_picker::PRUNE_CADENCE == 0 {
                    prune_behind(&mut candidates, z, 0.0);
                }
            }
            if candidates[0].state == SimState::Pruned {
                best_pruned += 1;
            }
        }
        best_pruned as f64 / decisions as f64
    }

    #[test]
    fn prune_behind_prunes_the_first_of_k_tied_at_most_one_time_in_twenty() {
        let decisions = 400;
        let bound = 0.05 + 3.0 * (0.05 * 0.95 / decisions as f64).sqrt();
        for k in [2, 4, 8, 16] {
            let share = best_pruned_share(k, 256, decisions);
            assert!(share <= bound, "{k}: {share}");
        }
    }

    // a running candidate whose rollouts, from the first iteration, had these
    // chances to win and equities
    fn rolled(wins: &[f64], equities: &[f64]) -> SimCandidate {
        let mut candidate = SimCandidate {
            id: None,
            play: SimPlay::Exchange {
                tiles: Box::new([]),
            }
            .to_play()
            .unwrap(),
            challenged_off: false,
            static_equity: 0.0,
            state: SimState::Running,
            pinned: false,
            first_iter: 1,
            wins: wins.into(),
            equities: equities.into(),
            objective: stats::Stats::new(),
            equity: stats::Stats::new(),
            spread: stats::Stats::new(),
            leaves: stats::Stats::new(),
            win: stats::Stats::new(),
            plies: Vec::new(),
            random_wins: Vec::new(),
            random_equities: Vec::new(),
        };
        wins.iter().for_each(|&win| candidate.win.update(win));
        (equities.iter()).for_each(|&equity| candidate.equity.update(equity));
        candidate
    }

    // a sim prunes by the chance to win, the leader the play a page sorting by
    // it lists first; but a candidate whose game is decided as the leader's
    // is, both won or both lost, by equity
    #[test]
    fn a_sim_prunes_by_the_chance_to_win_and_decided_games_by_equity() {
        // decided: within the margin a step gives of certain
        let d = 0.001;
        assert_eq!(outcome(1.0 - d, d), Outcome::Won);
        assert_eq!(outcome(d, d), Outcome::Lost);
        assert_eq!(outcome(1.0 - 2.0 * d, d), Outcome::Open);
        assert_eq!(outcome(2.0 * d, d), Outcome::Open);
        assert_eq!(outcome(1.0 - d, 0.0), Outcome::Open);
        assert_eq!(outcome(1.0, 0.0), Outcome::Won);
        assert_eq!(outcome(0.0, 0.0), Outcome::Lost);
        assert!(by_equity(1.0 - d, 1.0, d) && by_equity(0.0, d, d));
        assert!(!by_equity(1.0 - d, 1.0, 0.0));
        assert!(!by_equity(0.6, 1.0, d) && !by_equity(0.0, 1.0, d) && !by_equity(0.5, 0.5, d));
        // a step says whether it prunes, and to prune gives every setting,
        // each in range
        let asked =
            |json: &str| pruning_of(&serde_json::from_str(&sim_step_request(json)).unwrap());
        assert!(asked(r#"{"prune":false}"#).unwrap().is_none());
        let given = asked(r#"{"prune":true,"prune_every":16,"prune_z":3.5,"prune_decided":0.5}"#)
            .unwrap()
            .unwrap();
        assert_eq!((given.every, given.z, given.decided), (16, 3.5, 0.5));
        let below = asked(r#"{"prune":true,"prune_every":16,"prune_z":-1,"prune_decided":0.5}"#)
            .unwrap()
            .unwrap();
        assert_eq!(below.z, -1.0);
        let wide = asked(r#"{"prune":true,"prune_every":16,"prune_z":3.5,"prune_decided":0.6}"#)
            .unwrap()
            .unwrap();
        assert_eq!(wide.decided, 0.6);
        for (json, said) in [
            (r#""prune_z":3.5,"prune_decided":0.001"#, "prune_every: "),
            (r#""prune_every":16,"prune_decided":0.001"#, "prune_z: "),
            (r#""prune_every":16,"prune_z":3.5"#, "prune_decided: "),
            (
                r#""prune_every":0,"prune_z":3.5,"prune_decided":0.001"#,
                "prune_every: ",
            ),
            (
                r#""prune_every":16,"prune_z":3.5,"prune_decided":1.1"#,
                "prune_decided: ",
            ),
            (
                r#""prune_every":16,"prune_z":3.5,"prune_decided":-0.1"#,
                "prune_decided: ",
            ),
        ] {
            let err = asked(&format!(r#"{{"prune":true,{json}}}"#)).unwrap_err();
            assert!(err.starts_with(said), "{json}: {err}");
        }

        let z = move_picker::paired_z(move_picker::DEFAULT_NUM_SIM_ITERS);
        // 32 iterations alternating between two values
        let two = |a: f64, b: f64| (0..32).map(|i| [a, b][i % 2]).collect::<Vec<_>>();
        let standing = |candidates: &[SimCandidate]| {
            (candidates.iter())
                .map(|c| c.state.name())
                .collect::<Vec<_>>()
        };
        // two games won within the margin: the leader is the one of the higher
        // equity, though the other's chance to win is higher; with no margin
        // neither is won, and the leader is the higher chance to win
        let candidates = [
            rolled(&two(0.9995, 0.9995), &two(30.0, 30.0)),
            rolled(&two(0.9999, 0.9999), &two(20.0, 20.0)),
        ];
        assert!(std::ptr::eq(
            leader(&candidates, d).unwrap(),
            &candidates[0]
        ));
        assert!(std::ptr::eq(
            leader(&candidates, 0.0).unwrap(),
            &candidates[1]
        ));
        // two won games and an open one: the leader is the won one of the
        // higher equity, the other won one is behind it in equity, and the
        // open one, though its equity is the highest, is behind it in the
        // chance to win
        let mut candidates = [
            rolled(&two(1.0, 1.0), &two(20.0, 22.0)),
            rolled(&two(1.0, 1.0), &two(30.0, 33.0)),
            rolled(&two(0.5, 0.7), &two(90.0, 95.0)),
        ];
        assert!(std::ptr::eq(
            leader(&candidates, 0.0).unwrap(),
            &candidates[1]
        ));
        prune_behind(&mut candidates, z, 0.0);
        assert_eq!(standing(&candidates), ["pruned", "running", "pruned"]);
        // every game lost: the leader is the one of the highest equity, and
        // the others are behind it in equity
        let mut candidates = [
            rolled(&two(0.0, 0.0), &two(-90.0, -95.0)),
            rolled(&two(0.0, 0.0), &two(-20.0, -22.0)),
        ];
        prune_behind(&mut candidates, z, 0.0);
        assert_eq!(standing(&candidates), ["pruned", "running"]);
        // open games: the leader is the one of the highest chance to win, and
        // a play of more equity but less chance to win is behind it; a play
        // never apart from it in the chance to win is not
        let mut candidates = [
            rolled(&two(0.5, 0.7), &two(90.0, 95.0)),
            rolled(&two(0.6, 0.8), &two(10.0, 12.0)),
            rolled(&two(0.6, 0.8), &two(0.0, 1.0)),
        ];
        prune_behind(&mut candidates, z, 0.0);
        assert_eq!(standing(&candidates), ["pruned", "running", "running"]);
        // a paused candidate is not the leader, and is not pruned
        let mut candidates = [
            rolled(&two(0.6, 0.8), &two(10.0, 12.0)),
            rolled(&two(0.9, 0.9), &two(10.0, 12.0)),
        ];
        candidates[1].state = SimState::Paused;
        prune_behind(&mut candidates, z, 0.0);
        assert_eq!(standing(&candidates), ["running", "paused"]);

        // a sim far ahead: every rollout's chance to win is within 0.001 of 1,
        // though not 1 itself. Given that margin, CATS and the pass are
        // compared by equity, and the pass, which scores nothing now, is
        // pruned; by default neither game is decided, and chances to win this
        // near each other prune neither
        tiny_lexicon("tiny-sim-decided");
        let far_ahead = || {
            let sim = do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"tiny-sim-decided","leave":"noleave","rules":"CrosswordGame","scores":[1000,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4,"seed":7}}"#,
                cat_board()
            )))
            .unwrap();
            do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
            sim
        };
        let sim = far_ahead();
        let err = do_sim_step(
            sim,
            &sim_step_request(&format!(r#"{{"iterations":1,{}}}"#, pruning(1.1))),
            || 0.0,
            no_time,
        )
        .unwrap_err();
        assert!(err.starts_with("prune_decided: "), "{err}");
        let answer = step(sim, &format!(r#"{{"iterations":256,{}}}"#, pruning(0.001)));
        assert_eq!(states(&answer), ["running", "pruned"]);
        for c in 0..2 {
            let win = answer["candidates"][c]["win"]["mean"].as_f64().unwrap();
            assert_eq!(outcome(win, 0.001), Outcome::Won, "{win}");
            assert_eq!(outcome(win, 0.0), Outcome::Open, "{win}");
        }
        do_sim_free(sim).unwrap();
        let sim = far_ahead();
        let answer = step(sim, &format!(r#"{{"iterations":256,{}}}"#, pruning(0.0)));
        assert_eq!(states(&answer), ["running", "running"]);
        assert_eq!(ns(&answer), [256, 256]);
        do_sim_free(sim).unwrap();
    }

    // each candidate against a play: its chance to win, equity, and objective
    // less that play's, on the iterations both ran
    #[test]
    fn a_sim_compares_its_candidates_against_a_play() {
        let sim = cat_sim("tiny-sim-against");
        step(sim, r#"{"iterations":6,"prune":false}"#);
        do_sim_add(sim, &format!("[{AT}]")).unwrap();
        let answer = step(
            sim,
            &format!(r#"{{"iterations":4,"prune":false,"against":{CATS}}}"#),
        );
        let against = |c: usize, stat: &str| answer["candidates"][c]["against"][stat].clone();
        for stat in ["win", "equity", "objective"] {
            assert_eq!(
                against(0, stat),
                serde_json::json!({"n": 10, "mean": 0.0, "variance": 0.0})
            );
            assert_eq!(against(1, stat)["n"], 10);
            assert_eq!(against(2, stat)["n"], 4);
            assert!(against(1, stat)["mean"].as_f64().unwrap() < 0.0, "{stat}");
            // the pass and CATS ran the same iterations: the mean of the
            // difference is the difference of the means, the objective's as
            // the rollouts made it
            let mean = |c: usize| answer["candidates"][c][stat]["mean"].as_f64().unwrap();
            assert!(
                (against(1, stat)["mean"].as_f64().unwrap() - (mean(1) - mean(0))).abs() < 1e-9,
                "{stat}"
            );
        }
        // without one, none
        assert!(
            step(sim, r#"{"iterations":0,"prune":false}"#)["candidates"][0]
                .get("against")
                .is_none()
        );
        // a play not in the sim: refused before any step
        let err = do_sim_step(
            sim,
            &sim_step_request(&format!(
                r#"{{"iterations":3,"prune":false,"against":{SCAT}}}"#
            )),
            || 0.0,
            no_time,
        )
        .unwrap_err();
        assert_eq!(err, "against: not in the sim");
        assert_eq!(
            step(sim, r#"{"iterations":0,"prune":false}"#)["iterations"],
            10
        );
        do_sim_free(sim).unwrap();
    }

    #[test]
    fn a_sim_keeps_its_graph_evicted_and_a_freed_sim_is_gone() {
        let sim = cat_sim("tiny-sim-free");
        let before = step(sim, r#"{"iterations":4,"prune":false}"#);
        // the name can go while the sim lives: the sim keeps the graph it was
        // made with and steps on it as before
        assert!(evict_kwg("tiny-sim-free".into()).unwrap());
        let after = step(sim, r#"{"iterations":4,"prune":false}"#);
        assert_eq!(after["iterations"], 8);
        assert_eq!(
            before["candidates"].as_array().unwrap().len(),
            after["candidates"].as_array().unwrap().len()
        );
        // a sim of a lexicon no longer cached
        let err = do_sim_new(&sim_new_request(&format!(
            r#"{{"rack":[{S}],"board":{},"lexicon":"tiny-sim-free","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4}}"#,
            cat_board()
        )))
        .unwrap_err();
        assert_eq!(err, "missing kwg");
        do_sim_free(sim).unwrap();
        for err in [
            do_sim_step(
                sim,
                &sim_step_request(r#"{"iterations":1,"prune":false}"#),
                || 0.0,
                no_time,
            )
            .unwrap_err(),
            do_sim_add(sim, &format!("[{PASS}]")).unwrap_err(),
            do_sim_free(sim).unwrap_err(),
        ] {
            assert!(err.contains("freed"), "{err}");
        }
    }

    // two sims' shared candidates, in the first's order, each with its change
    // in the chance to win and in equity, the change's error from both sims'
    // variances, its z, and whether that is past prune_z split over them; a
    // sim against itself changes nothing
    #[test]
    fn two_sims_compare_their_shared_candidates() {
        let lexicon = "tiny-sim-compare";
        tiny_lexicon(lexicon);
        let sim_of = |seed: u64| {
            do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":2,"seed":{seed}}}"#,
                cat_board()
            )))
            .unwrap()
        };
        let (one, two) = (sim_of(7), sim_of(8));
        do_sim_add(one, &format!("[{CATS},{PASS},{AT}]")).unwrap();
        do_sim_add(two, &format!("[{PASS},{CATS}]")).unwrap();
        let a = step(one, r#"{"iterations":20,"prune":false}"#);
        let b = step(two, r#"{"iterations":30,"prune":false}"#);
        let answer = report(&do_sim_compare(one, two, r#"{"prune_z":2.0}"#).unwrap());
        // the noise z as the answer carries it, through serde_json both ways
        let noise_z = serde_json::to_string(&move_picker::z_among(2.0, 2)).unwrap();
        let noise_z: serde_json::Value = serde_json::from_str(&noise_z).unwrap();
        assert_eq!(answer["noise_z"], noise_z);
        let rows = answer["candidates"].as_array().unwrap();
        // AT is the first sim's alone
        assert_eq!(rows.len(), 2);
        for (row, (i, j)) in rows.iter().zip([(0, 1), (1, 0)]) {
            let (mine, theirs) = (&a["candidates"][i], &b["candidates"][j]);
            assert_eq!(row["play"], mine["play"]);
            for stat in ["win", "equity"] {
                let mean = |c: &serde_json::Value| c[stat]["mean"].as_f64().unwrap();
                let var = |c: &serde_json::Value| {
                    c[stat]["variance"].as_f64().unwrap() / c["n"].as_f64().unwrap()
                };
                let change = mean(mine) - mean(theirs);
                let error = (var(mine) + var(theirs)).sqrt();
                let got = &row[stat];
                assert!((got["change"].as_f64().unwrap() - change).abs() < 1e-9);
                assert!((got["error"].as_f64().unwrap() - error).abs() < 1e-9);
                if error > 0.0 {
                    let z = got["z"].as_f64().unwrap();
                    assert!((z - change / error).abs() < 1e-6);
                    assert_eq!(got["beyond"], z.abs() > answer["noise_z"].as_f64().unwrap());
                } else {
                    assert!(got["z"].is_null() && got["beyond"] == false, "{got}");
                }
            }
        }
        let same = report(&do_sim_compare(one, one, r#"{"prune_z":2.0}"#).unwrap());
        for row in same["candidates"].as_array().unwrap() {
            for stat in ["win", "equity"] {
                assert_eq!(row[stat]["change"], 0.0, "{row}");
                assert_eq!(row[stat]["beyond"], false, "{row}");
            }
        }
        // a freed sim is refused
        do_sim_free(two).unwrap();
        let err = do_sim_compare(one, two, r#"{"prune_z":2.0}"#).unwrap_err();
        assert!(err.contains("freed"), "{err}");
        do_sim_free(one).unwrap();
    }

    // an opponent that knows none of the lexicon's words places no tile in a
    // rollout, so its plies score nothing, while the mover's do; a word of a
    // tile outside the alphabet is refused
    #[test]
    fn a_sims_opponent_never_plays_a_word_it_does_not_know() {
        let lexicon = "tiny-sim-unknown";
        tiny_lexicon(lexicon);
        let every = [
            [A, T].to_vec(),
            vec![T, A],
            vec![A, S],
            vec![E, S],
            vec![E, T],
            vec![C, A, T],
            vec![A, C, T],
            vec![C, A, T, S],
            vec![S, C, A, T],
            vec![A, C, T, S],
            vec![E, A, T],
            vec![A, T, E],
            vec![T, E, A],
            vec![E, T, A],
            vec![E, A, T, S],
            vec![S, E, A, T],
            vec![T, E, A, S],
            vec![S, A, T],
            vec![S, E, T],
        ];
        let request = |unknown: &str| {
            sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":4,"seed":7,"opponent_unknown":{unknown}}}"#,
                cat_board()
            ))
        };
        let sim = do_sim_new(&request(&serde_json::to_string(&every).unwrap())).unwrap();
        do_sim_add(sim, &format!("[{PASS}]")).unwrap();
        let answer = step(sim, r#"{"iterations":20,"prune":false}"#);
        let plies = answer["candidates"][0]["plies"].as_array().unwrap();
        let mut mover_scored = 0.0;
        for ply in plies {
            let score = ply["score"]["mean"].as_f64().unwrap();
            if ply["player"] == 1 {
                assert_eq!(score, 0.0, "{ply}");
            } else {
                mover_scored += score;
            }
        }
        assert!(mover_scored > 0.0, "{answer}");
        do_sim_free(sim).unwrap();
    }

    // with compare_random, each candidate is also rolled out with the
    // opponent's rack random, paired by iteration: where nothing of that rack
    // is known, the two arms are one, so every change is 0, of no error, z 0,
    // and none beyond noise_z, the step's prune_z split over the candidates
    // (z_among); without it, change and noise_z are null
    #[test]
    fn a_sims_random_arm_pairs_each_candidate_with_itself() {
        let lexicon = "tiny-sim-random-arm";
        tiny_lexicon(lexicon);
        let request = |known: &str| {
            sim_new_request(&format!(
                r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":2,"seed":7,"compare_random":true,"known":{known}}}"#,
                cat_board()
            ))
        };
        let sim = do_sim_new(&request("[]")).unwrap();
        do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
        let stepped = r#"{"iterations":12,"prune":false,"prune_z":2.0}"#;
        let answer = step(sim, stepped);
        // the split as the answer's JSON carries it
        let noise_z = serde_json::to_string(&move_picker::z_among(2.0, 2)).unwrap();
        let noise_z = serde_json::from_str::<f64>(&noise_z).unwrap();
        assert_eq!(answer["noise_z"].as_f64(), Some(noise_z), "{answer}");
        for c in answer["candidates"].as_array().unwrap() {
            let change = &c["change"];
            assert_eq!(change["n"], 12, "{c}");
            for field in ["equity", "equity_se", "win", "win_se", "z"] {
                assert_eq!(change[field], 0.0, "{c}");
            }
            assert_eq!(change["beyond"], false, "{c}");
        }
        do_sim_free(sim).unwrap();
        // with tiles known, the arms differ, each pair on the same iteration
        let sim = do_sim_new(&request(&format!("[{S},{E}]"))).unwrap();
        do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
        let answer = step(sim, stepped);
        assert_eq!(answer["noise_z"].as_f64(), Some(noise_z), "{answer}");
        for c in answer["candidates"].as_array().unwrap() {
            let change = &c["change"];
            let (win, win_se) = (
                change["win"].as_f64().unwrap(),
                change["win_se"].as_f64().unwrap(),
            );
            let z = if win_se > 0.0 { win / win_se } else { 0.0 };
            assert!((change["z"].as_f64().unwrap() - z).abs() < 1e-9, "{c}");
            let beyond = win_se > 0.0 && z.abs() > noise_z;
            assert_eq!(change["beyond"], beyond, "{c}");
            assert!(change["equity_se"].as_f64().unwrap() >= 0.0, "{c}");
        }
        do_sim_free(sim).unwrap();
        // without the arm, no candidate says it
        let sim = do_sim_new(
            &request("[]").replace(r#""compare_random":true"#, r#""compare_random":false"#),
        )
        .unwrap();
        do_sim_add(sim, &format!("[{PASS}]")).unwrap();
        let answer = step(sim, r#"{"iterations":1,"prune":false,"prune_z":2.0}"#);
        assert!(answer["candidates"][0]["change"].is_null(), "{answer}");
        assert!(answer["noise_z"].is_null(), "{answer}");
        do_sim_free(sim).unwrap();
    }

    // each ply names the player playing it, the players taking turns from the
    // opponent's reply on, and the mover's lead through it: on one rollout,
    // the candidate's score, plus the mover's scores, less the opponent's
    #[test]
    fn a_sims_plies_say_whose_they_are_and_the_lead_through_them() {
        let lexicon = "tiny-sim-plies-lead";
        tiny_lexicon(lexicon);
        let sim = do_sim_new(&sim_new_request(&format!(
            r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":3,"seed":7}}"#,
            cat_board()
        )))
        .unwrap();
        do_sim_add(sim, &format!("[{CATS}]")).unwrap();
        let answer = step(sim, r#"{"iterations":1,"prune":false}"#);
        let cats = &answer["candidates"][0];
        let mut lead = cats["play"]["score"].as_f64().unwrap();
        for (i, ply) in cats["plies"].as_array().unwrap().iter().enumerate() {
            let player = (1 + i) % 2;
            assert_eq!(ply["player"], player, "{ply}");
            let score = ply["score"]["mean"].as_f64().unwrap();
            lead += if player == 0 { score } else { -score };
            assert!(
                (ply["lead"]["mean"].as_f64().unwrap() - lead).abs() < 1e-9,
                "{ply}"
            );
        }
        do_sim_free(sim).unwrap();
    }

    // a leave of six tiles drawing one from S, S, and E: the racks with S (two
    // ways) and with E (one way), each worth the equity of its best play, as
    // analyze lists it first; prepared once, each draw asked answers its
    // value, that less the mean, and the shares below and equal weighed by
    // those ways, by hand, and the same mean and deviation
    #[test]
    fn a_draws_value_is_weighed_over_every_draw_the_bag_allowed() {
        let lexicon = "tiny-draw-value";
        tiny_lexicon(lexicon);
        let kwg = CACHED_KWG.read().unwrap()[lexicon].clone();
        // nothing is asked of before a prepare
        let err = do_draw_value_of(&format!(r#"{{"drawn":[{S}]}}"#)).unwrap_err();
        assert!(err.contains("draw_value_prepare"), "{err}");
        let kept = [A, T, A, T, A, T];
        // on the cat board, each rack generated (few draws); on the empty
        // board, the census sheet
        let empty_board = serde_json::to_string(&vec![vec![0i8; 15]; 15]).unwrap();
        for board in [cat_board(), empty_board] {
            let best = |tile: u8| {
                let rack = [&kept[..], &[tile]].concat();
                let answer = report(
                    &do_analyze(
                        serde_json::from_str(&format!(
                            r#"{{"rack":{rack:?},"board":{board},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","count":1,"exchanges":0,"pass_as_candidate":false}}"#,
                        ))
                        .unwrap(),
                        &kwg,
                    )
                    .unwrap(),
                );
                answer[0]["equity"].as_f64().unwrap()
            };
            let (s, e) = (best(S), best(E));
            let mean = (2.0 * s + e) / 3.0;
            let sd = ((2.0 * s * s + e * e) / 3.0 - mean * mean).max(0.0).sqrt();
            let close = |got: &serde_json::Value, want: f64| {
                assert!((got.as_f64().unwrap() - want).abs() < 1e-9, "{got} {want}");
            };
            let prepared = report(
                &do_draw_value_prepare(&format!(
                    r#"{{"board":{board},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","kept":{kept:?},"unseen":[{S},{S},{E}]}}"#,
                ))
                .unwrap(),
            );
            close(&prepared["mean"], mean);
            close(&prepared["sd"], sd);
            assert_eq!(prepared["draws"], 3, "{prepared}");
            for (drawn, value, others) in [(S, s, e), (E, e, s), (S, s, e)] {
                let answer =
                    report(&do_draw_value_of(&format!(r#"{{"drawn":[{drawn}]}}"#)).unwrap());
                close(&answer["value"], value);
                close(&answer["vs_average"], value - mean);
                assert_eq!(answer["mean"], prepared["mean"], "{answer}");
                assert_eq!(answer["sd"], prepared["sd"], "{answer}");
                let (mine, theirs) = if drawn == S { (2.0, 1.0) } else { (1.0, 2.0) };
                let below = if others < value { theirs / 3.0 } else { 0.0 };
                let equal = if others == value { 1.0 } else { mine / 3.0 };
                close(&answer["below"], below);
                close(&answer["equal"], equal);
                assert_eq!(answer["draws"], 3, "{answer}");
            }
        }
        // tiles drawn that are no draw prepared, or past the alphabet, are
        // refused
        for drawn in [format!("[{E},{E}]"), "[99]".to_string()] {
            let err = do_draw_value_of(&format!(r#"{{"drawn":{drawn}}}"#)).unwrap_err();
            assert!(err.starts_with("drawn: "), "{err}");
        }
    }

    // analyze lists a pass among the plays when pass_as_candidate asks, and
    // otherwise only when no other play is possible
    #[test]
    fn analyze_lists_a_pass_when_asked() {
        let lexicon = "tiny-analyze-pass";
        tiny_lexicon(lexicon);
        let kwg = CACHED_KWG.read().unwrap()[lexicon].clone();
        let passes = |as_candidate: bool| {
            let answer = report(
                &do_analyze(
                    serde_json::from_str(&format!(
                        r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","count":1000,"exchanges":0,"pass_as_candidate":{as_candidate}}}"#,
                        cat_board()
                    ))
                    .unwrap(),
                    &kwg,
                )
                .unwrap(),
            );
            let plays = answer.as_array().unwrap();
            assert!(plays.iter().any(|play| play["action"] == "play"));
            (plays.iter())
                .filter(|play| {
                    play["action"] == "exchange" && play["tiles"] == serde_json::json!([])
                })
                .count()
        };
        assert_eq!(passes(true), 1);
        assert_eq!(passes(false), 0);
    }

    // a sim's draws are its seed's, stratified or not: two sims of one seed
    // and one choice answer alike
    #[test]
    fn a_sims_draws_are_its_seeds_stratified_or_not() {
        let lexicon = "tiny-sim-stratified";
        tiny_lexicon(lexicon);
        for stratified in [true, false] {
            let answers = [0, 1].map(|_| {
                let sim = do_sim_new(&sim_new_request(&format!(
                    r#"{{"rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":2,"seed":7,"stratified":{stratified}}}"#,
                    cat_board()
                )))
                .unwrap();
                do_sim_add(sim, &format!("[{CATS},{PASS}]")).unwrap();
                let answer = step(sim, r#"{"iterations":8,"prune":false}"#);
                do_sim_free(sim).unwrap();
                answer
            });
            assert_eq!(answers[0], answers[1], "{stratified}");
        }
    }

    // with exact_emptying, a candidate emptying the bag is valued over every
    // rack the opponent can hold, the same each iteration, and says so with
    // its racks and those it lost or tied; one not emptying it, or the same
    // sim without the switch, says it is not exact
    #[test]
    fn a_sim_values_a_bag_emptying_candidate_over_every_rack() {
        let lexicon = "tiny-sim-exact";
        tiny_lexicon(lexicon);
        let rack = [S, B, D, F, G, H, I];
        // the opponent holds 7 of these 8 distinct tiles, the bag the other
        let others = [E, S, B, D, F, G, H, I];
        let board = late_board(&[&rack[..], &others].concat());
        for exact_emptying in [true, false] {
            let sim = do_sim_new(&sim_new_request(&format!(
                r#"{{"rack":{rack:?},"board":{board},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"plies":null,"seed":7,"exact_emptying":{exact_emptying}}}"#
            )))
            .unwrap();
            do_sim_add(sim, &format!("[{LATE_CATS},{PASS}]")).unwrap();
            let answer = step(sim, r#"{"iterations":5,"prune":false}"#);
            let cats = &answer["candidates"][0];
            let pass = &answer["candidates"][1];
            assert_eq!(cats["exact"], exact_emptying, "{cats}");
            assert_eq!(pass["exact"], false, "{pass}");
            assert_eq!(pass["deals"], 0, "{pass}");
            if exact_emptying {
                assert_eq!(cats["deals"], others.len(), "{cats}");
                let lost = cats["lost"].as_u64().unwrap();
                let tied = cats["tied"].as_u64().unwrap();
                assert!(lost + tied <= others.len() as u64, "{cats}");
                // the same value each iteration, and no ply rolled out
                assert_eq!(cats["equity"]["variance"], 0.0, "{cats}");
                assert_eq!(cats["n"], 5, "{cats}");
                let plies = cats["plies"].as_array().unwrap();
                assert!(plies.iter().all(|ply| ply["n"] == 0), "{cats}");
            } else {
                assert_eq!(cats["deals"], 0, "{cats}");
            }
            do_sim_free(sim).unwrap();
        }
    }

    // a late board, as json: CAT across row 2 from column 6, and, from row 7
    // on, every other tile but those the racks hold (a blank as an A), which
    // no play can touch, its runs being no words
    fn late_board(racks: &[u8]) -> String {
        late_board_of("CrosswordGame", racks)
    }

    // the same under these rules: their board and their tiles
    fn late_board_of(rules: &str, racks: &[u8]) -> String {
        do_this_on_startup().unwrap();
        let game_config = CACHED_GAME_CONFIG.read().unwrap()[rules].clone();
        let alphabet = game_config.alphabet();
        let mut left = (0..alphabet.len())
            .map(|tile| alphabet.freq(tile))
            .collect::<Vec<_>>();
        for &tile in racks.iter().chain(&[C, A, T]) {
            left[tile as usize] -= 1;
        }
        let dim = game_config.board_layout().dim();
        let mut board = vec![vec![0i8; dim.cols as usize]; dim.rows as usize];
        board[2][6] = C as i8;
        board[2][7] = A as i8;
        board[2][8] = T as i8;
        let mut squares = board[7..].iter_mut().flatten();
        for (tile, &count) in left.iter().enumerate() {
            for _ in 0..count {
                *squares.next().unwrap() = if tile == 0 { -(A as i8) } else { tile as i8 };
            }
        }
        serde_json::to_string(&board).unwrap()
    }

    // an endgame of the late board, player 0 to move, with what more is given
    fn endgame_of(lexicon: &str, rack: &[u8], others: &[u8], more: &str) -> Result<u32, String> {
        tiny_lexicon(lexicon);
        let racks = rack.iter().chain(others).copied().collect::<Vec<_>>();
        do_endgame_new(
            &endgame_new_request(&format!(
                r#"{{"rack":{rack:?},"board":{},"lexicon":"{lexicon}","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0{more}}}"#,
                late_board(&racks)
            )),
            none_held,
            no_page,
        )
    }

    // a program's memory read as holding nothing, so that an endgame made
    // under a cap smaller than the tests hold is not refused for it
    fn none_held() -> usize {
        0
    }

    // a page's memory as none, so an endgame's cap is its own
    fn no_page() -> usize {
        0
    }

    // a clock that never moves, so no step runs out of time
    fn frozen() -> std::time::Duration {
        std::time::Duration::ZERO
    }

    fn endgame_step(handle: u32, req: &str) -> serde_json::Value {
        report(&do_endgame_step(handle, &endgame_step_request(req), frozen, held_bytes).unwrap())
    }

    fn with_draws(handle: u32, answer: &serde_json::Value) -> Vec<serde_json::Value> {
        (0..answer["candidates"].as_array().unwrap().len())
            .map(|i| {
                let one = endgame_step(handle, &format!(r#"{{"ms":0,"draws_of":{i}}}"#));
                one["candidates"][i].clone()
            })
            .collect()
    }

    // an answer says what stopped its search short of the end (nothing before
    // a step solves, and nothing once exact), and with tiles in the bag each
    // candidate says the deals it wins, a tie counted half
    #[test]
    fn an_endgame_says_what_stopped_it_and_the_deals_each_play_wins() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        for model in ["info_sets", "random_draws"] {
            let handle = endgame_of(
                "tiny-endgame-won",
                &rack,
                &others,
                &format!(r#","model":"{model}","exchanges":[0,0]"#),
            )
            .unwrap();
            let before = endgame_step(handle, r#"{"ms":0}"#);
            assert!(before["stopped"].is_null(), "{before}");
            let answer = endgame_step(handle, r#"{"ms":null}"#);
            assert_eq!(answer["exact"], true, "{answer}");
            assert!(answer["stopped"].is_null(), "{answer}");
            let candidates = answer["candidates"].as_array().unwrap();
            assert!(!candidates.is_empty());
            for candidate in candidates {
                let deals = candidate["deals"].as_f64().unwrap();
                let win = candidate["win"].as_f64().unwrap();
                let won = candidate["won"].as_f64().unwrap();
                assert!((won - win * deals).abs() < 1e-9, "{candidate}");
                assert!((0.0..=deals).contains(&won), "{candidate}");
            }
            let brief = endgame_step(handle, r#"{"ms":0,"brief":true}"#);
            assert!(brief["stopped"].is_null(), "{brief}");
            do_endgame_free(handle).unwrap();
        }
    }

    // the bytes held count every byte live, so never fewer than a buffer kept
    #[test]
    fn the_wasm_says_how_many_bytes_it_holds() {
        let kept = std::hint::black_box(vec![1u8; 1 << 20]);
        assert!(memory_held() >= kept.len() as f64);
        drop(kept);
    }

    #[test]
    fn shortlist_moves_survive_switching_from_sim_to_endgame_and_back() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let lexicon = "tiny-end-shortlist-switch";
        tiny_lexicon(lexicon);
        let all_tiles = [rack.as_slice(), others.as_slice()].concat();
        let mut request = serde_json::json!({
            "rack": rack,
            "board": report(&late_board(&all_tiles)),
            "lexicon": lexicon,
            "rules": "CrosswordGame",
            "scores": [0, 0],
            "turn": 0,
            "zero_turns": 0,
            "pass_turns": 0,
            "model": "random_draws",
            "exchanges": [0, 0],
            "cuts": false,
            "leave": "noleave",
            "plies": 2,
            "seed": 7,
        });
        let reference = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        let full = endgame_step(reference, r#"{"ms":60000}"#);
        assert_eq!(full["exact"], true);
        let play = &full["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["play"]["action"] == "play")
            .unwrap()["play"];
        let shortlist = shortlist::do_new(&request.to_string()).unwrap();
        let ids = shortlist::do_add(
            shortlist,
            &format!("[{},{PASS}]", sim_play(&play.to_string())),
        )
        .unwrap();
        request["shortlist"] = serde_json::json!(shortlist);

        let sim = do_sim_new(&sim_new_request(&request.to_string())).unwrap();
        assert_eq!(
            do_sim_change_ids(sim, &ids, SimChange::Add).unwrap(),
            [0, 0]
        );
        do_sim_free(sim).unwrap();

        let endgame = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        do_endgame_prioritize(endgame, &[ids[1]]).unwrap();
        assert!(do_endgame_prioritize(endgame, &[u32::MAX]).is_err());
        let saved = ENDGAMES.lock().unwrap().live[&endgame].priority.clone();
        assert!(matches!(
            saved.unwrap().as_ref(),
            [movegen::Play::Exchange { tiles }] if tiles.is_empty()
        ));
        assert_eq!(endgame_step(endgame, r#"{"ms":0}"#)["exact"], false);
        let solved = endgame_step(endgame, r#"{"ms":60000}"#);
        assert_eq!(full["candidates"], solved["candidates"]);
        let by_id = format!(
            r#"{{"ms":0,"draws_of":{{"id":{}}},"candidates_range":[0,0]}}"#,
            ids[0]
        );
        let by_play = format!(r#"{{"ms":0,"draws_of":{play},"candidates_range":[0,0]}}"#);
        assert_eq!(
            endgame_step(endgame, &by_id),
            endgame_step(endgame, &by_play)
        );
        do_endgame_prioritize(endgame, &[]).unwrap();
        do_endgame_free(endgame).unwrap();

        request["root_ids"] = serde_json::json!([ids[0]]);
        let fixed = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        let one = endgame_step(fixed, r#"{"ms":60000}"#);
        assert_eq!(one["exact"], true);
        assert_eq!(one["play"], *play);
        assert_eq!(one["candidates"].as_array().unwrap().len(), 1);
        do_endgame_free(fixed).unwrap();
        request["root_ids"] = serde_json::json!([ids[1], ids[1]]);
        let twice = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        let answer = endgame_step(twice, r#"{"ms":60000}"#);
        assert_eq!(answer["candidates"].as_array().unwrap().len(), 1);
        do_endgame_free(twice).unwrap();
        request["root_ids"] = serde_json::json!([ids[0]]);
        do_endgame_free(reference).unwrap();
        let resumed = do_sim_new(&sim_new_request(&request.to_string())).unwrap();
        assert_eq!(
            do_sim_change_ids(resumed, &ids, SimChange::Add).unwrap(),
            [0, 0]
        );
        do_sim_free(resumed).unwrap();
        shortlist::do_free(shortlist).unwrap();
    }

    #[test]
    fn an_endgame_takes_a_sims_changes_to_its_moves() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let lexicon = "tiny-end-steer";
        tiny_lexicon(lexicon);
        let all_tiles = [rack.as_slice(), others.as_slice()].concat();
        let mut request = serde_json::json!({
            "rack": rack, "board": report(&late_board(&all_tiles)), "lexicon": lexicon,
            "rules": "CrosswordGame", "scores": [0, 0], "turn": 0, "zero_turns": 0,
            "pass_turns": 0, "model": "random_draws", "exchanges": [0, 0], "cuts": false,
        });
        let reference = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        let full = endgame_step(reference, r#"{"ms":60000}"#);
        assert_eq!(full["exact"], true);
        let rows = full["candidates"].as_array().unwrap();
        assert!(rows.len() >= 2);
        let first = rows[0]["play"].clone();
        let change = |endgame: u32, change: SimChange| {
            report(&do_endgame_change(endgame, &format!("[{first}]"), change).unwrap())[0]["was"]
                .clone()
        };
        let endgame = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        assert_eq!(change(endgame, SimChange::Pause), "running");
        assert_eq!(change(endgame, SimChange::Resume), "paused");
        assert_eq!(endgame_step(endgame, r#"{"ms":60000}"#), full);
        assert_eq!(change(endgame, SimChange::Pause), "running");
        let paused = endgame_step(endgame, r#"{"ms":60000}"#);
        assert_ne!(paused["play"], first);
        let listed = paused["candidates"].as_array().unwrap();
        assert!(listed.len() == rows.len() && listed.last().unwrap()["play"] == first);
        assert_eq!(change(endgame, SimChange::Resume), "paused");
        assert_eq!(
            endgame_step(endgame, r#"{"ms":60000}"#)["candidates"],
            full["candidates"]
        );
        let shortlist = shortlist::do_new(&request.to_string()).unwrap();
        let ids =
            shortlist::do_add(shortlist, &format!("[{}]", sim_play(&first.to_string()))).unwrap();
        request["shortlist"] = serde_json::json!(shortlist);
        let endgame = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        endgame_step(endgame, r#"{"ms":60000}"#);
        assert_eq!(
            do_endgame_change_ids(endgame, &ids, SimChange::Remove).unwrap(),
            [1]
        );
        let removed = endgame_step(endgame, r#"{"ms":0}"#);
        assert_eq!(
            removed["candidates"].as_array().unwrap().len() + 1,
            rows.len()
        );
        assert_eq!(
            do_endgame_change_ids(endgame, &ids, SimChange::Add).unwrap(),
            [0]
        );
        assert_eq!(
            endgame_step(endgame, r#"{"ms":60000}"#)["candidates"],
            full["candidates"]
        );
        do_endgame_free(endgame).unwrap();
        shortlist::do_free(shortlist).unwrap();
        do_endgame_free(reference).unwrap();
        let one = [S, B, D, F, G, H, I, E, S, B, D, F, G, H, I];
        request["board"] = report(&late_board(&one));
        request.as_object_mut().unwrap().remove("shortlist");
        let reference = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        let full = endgame_step(reference, r#"{"ms":60000}"#);
        assert_eq!(full["exact"], true);
        assert_eq!(full["bag"], 1);
        let rows = full["candidates"].as_array().unwrap();
        assert!(rows.len() >= 2);
        let first = rows[0]["play"].clone();
        let change = |endgame: u32, change: SimChange| {
            report(&do_endgame_change(endgame, &format!("[{first}]"), change).unwrap())[0]["was"]
                .clone()
        };
        let endgame = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        assert_eq!(change(endgame, SimChange::Pause), "running");
        assert_eq!(change(endgame, SimChange::Resume), "paused");
        assert_eq!(endgame_step(endgame, r#"{"ms":60000}"#), full);
        assert_eq!(change(endgame, SimChange::Pause), "running");
        let paused = endgame_step(endgame, r#"{"ms":60000}"#);
        assert_ne!(paused["play"], first);
        let listed = paused["candidates"].as_array().unwrap();
        assert!(listed.len() == rows.len() && *listed.last().unwrap() == rows[0]);
        assert_eq!(change(endgame, SimChange::Remove), "paused");
        let removed = endgame_step(endgame, r#"{"ms":0}"#);
        assert_eq!(removed["candidates"].as_array().unwrap()[..], rows[1..]);
        assert_eq!(change(endgame, SimChange::Add), "absent");
        assert_eq!(
            endgame_step(endgame, r#"{"ms":60000}"#)["candidates"],
            full["candidates"]
        );
        do_endgame_free(endgame).unwrap();
        do_endgame_free(reference).unwrap();
    }

    #[test]
    fn an_empty_bags_endgame_takes_a_sims_changes_to_its_moves() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H];
        let lexicon = "tiny-end-steer-empty";
        tiny_lexicon(lexicon);
        let all_tiles = [rack.as_slice(), others.as_slice()].concat();
        let request = serde_json::json!({
            "rack": rack, "board": report(&late_board(&all_tiles)), "lexicon": lexicon,
            "rules": "CrosswordGame", "scores": [0, 0], "turn": 0, "zero_turns": 0,
            "pass_turns": 0,
        });
        let step = r#"{"ms":60000,"first_moves_ms":60000}"#;
        let reference = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        let full = endgame_step(reference, step);
        assert_eq!(full["exact"], true);
        assert_eq!(full["bag"], 0);
        let rows = full["candidates"].as_array().unwrap();
        assert!(rows.len() >= 2);
        let first = rows[0]["play"].clone();
        assert_eq!(full["play"], first);
        let change = |endgame: u32, play: &serde_json::Value, change: SimChange| {
            report(&do_endgame_change(endgame, &format!("[{play}]"), change).unwrap())[0]["was"]
                .clone()
        };
        // what a step answers, not how it searched (a warm table finishes
        // sooner, with a shorter line)
        let answered = |a: &serde_json::Value| {
            ["play", "value", "exact", "candidates"].map(|key| a[key].clone())
        };
        let endgame = do_endgame_new(
            &endgame_new_request(&request.to_string()),
            none_held,
            no_page,
        )
        .unwrap();
        assert_eq!(change(endgame, &first, SimChange::Pause), "running");
        assert_eq!(change(endgame, &first, SimChange::Resume), "paused");
        assert_eq!(endgame_step(endgame, step), full);
        assert_eq!(change(endgame, &first, SimChange::Pause), "running");
        assert_eq!(change(endgame, &first, SimChange::Pause), "paused");
        let paused = endgame_step(endgame, step);
        assert_eq!(paused["exact"], true);
        assert_eq!(paused["play"], rows[1]["play"]);
        assert_eq!(paused["value"], rows[1]["value"]);
        let listed = paused["candidates"].as_array().unwrap();
        assert_eq!(listed.len(), rows.len());
        assert_eq!(listed[..rows.len() - 1], rows[1..]);
        assert_eq!(*listed.last().unwrap(), rows[0]);
        assert_eq!(change(endgame, &first, SimChange::Resume), "paused");
        assert_eq!(answered(&endgame_step(endgame, step)), answered(&full));
        let removed =
            report(&do_endgame_change(endgame, &format!("[{first}]"), SimChange::Remove).unwrap());
        assert_eq!(removed[0]["was"], "running");
        let without = endgame_step(endgame, step);
        assert_eq!(without["play"], rows[1]["play"]);
        assert_eq!(without["candidates"].as_array().unwrap()[..], rows[1..]);
        assert_eq!(change(endgame, &first, SimChange::Pause), "absent");
        assert_eq!(change(endgame, &first, SimChange::Add), "absent");
        assert_eq!(answered(&endgame_step(endgame, step)), answered(&full));
        let exchange = serde_json::json!({"action": "exchange", "tiles": [B]});
        assert_eq!(change(endgame, &exchange, SimChange::Add), "absent");
        for row in rows {
            change(endgame, &row["play"], SimChange::Pause);
        }
        let held = endgame_step(endgame, step);
        assert_eq!(held["candidates"].as_array().unwrap().len(), rows.len());
        do_endgame_free(endgame).unwrap();
        do_endgame_free(reference).unwrap();
    }

    fn first_timed_bag_move(
        mut fresh: impl FnMut() -> u32,
        step: impl Fn(u32, u64) -> serde_json::Value,
    ) -> (u32, serde_json::Value) {
        for ms in 1..=60_000 {
            let handle = fresh();
            let answer = step(handle, ms);
            if answer["moves"][0].as_u64().unwrap_or(0) != 0 {
                assert_eq!(answer["moves"][0], 1, "{answer}");
                assert_eq!(answer["exact"], false, "{answer}");
                return (handle, answer);
            }
            do_endgame_free(handle).unwrap();
        }
        panic!("the timed step did not value a move");
    }

    #[test]
    fn an_endgame_uses_the_saved_order_in_a_timed_step() {
        let lexicon = "tiny-end-shortlist-order";
        tiny_lexicon(lexicon);
        let rack = [S, B, D, F, G, H, I];
        let tiles = [S, B, D, F, G, H, I, E, S, B, D, F, G, H, I];
        let request = serde_json::json!({
            "rack": rack, "board": report(&late_board(&tiles)), "lexicon": lexicon,
            "rules": "CrosswordGame", "scores": [0, 0], "turn": 0, "zero_turns": 0,
            "pass_turns": 0, "model": "random_draws",
        });
        let (endgame, short) = first_timed_bag_move(
            || {
                let shortlist = shortlist::do_new(&request.to_string()).unwrap();
                let ids = shortlist::do_add(shortlist, &format!("[{PASS}]")).unwrap();
                let mut attached = request.clone();
                attached["shortlist"] = serde_json::json!(shortlist);
                let endgame = do_endgame_new(
                    &endgame_new_request(&attached.to_string()),
                    none_held,
                    no_page,
                )
                .unwrap();
                do_endgame_prioritize(endgame, &ids).unwrap();
                shortlist::do_free(shortlist).unwrap();
                endgame
            },
            |handle, ms| {
                let step = endgame_step_request(&serde_json::json!({"ms":ms}).to_string());
                report(&do_endgame_step(handle, &step, ticking, none_held).unwrap())
            },
        );
        assert_eq!(short["candidates"][0]["play"], report(PASS), "{short}");
        assert!(endgame_step(endgame, r#"{"ms":60000}"#)["exact"] == true);
        do_endgame_free(endgame).unwrap();
    }

    #[test]
    fn a_committed_one_tile_request_requires_an_explicit_position() {
        let lexicon = "tiny-end-committed-fields";
        let rules = "CrosswordGame/spanish";
        tiny_lexicon(lexicon);
        let rack = [A, A, E, E, S, T, C];
        let unseen = [A, A, E, E, B, D, H, T];
        let tiles = rack.into_iter().chain(unseen).collect::<Vec<_>>();
        let mut request = serde_json::json!({
            "rack": rack, "board": report(&late_board_of(rules, &tiles)), "lexicon": lexicon,
            "rules": rules, "scores": [0, 0], "turn": 0, "zero_turns": 0, "pass_turns": 0,
        });
        let make = |req: &serde_json::Value| {
            do_endgame_new(&endgame_new_request(&req.to_string()), none_held, no_page)
        };
        assert!(make(&request).unwrap_err().starts_with("model:"));
        request["model"] = serde_json::json!("random_draws");
        assert!(make(&request).unwrap_err().starts_with("exchanges:"));
        request["exchanges"] = serde_json::json!([0, 0]);
        let reference = make(&request).unwrap();
        let full = endgame_step(reference, r#"{"ms":60000}"#);
        assert_eq!(full["exact"], true);
        assert_eq!(full["bag"], 1);
        let rows = full["candidates"].as_array().unwrap();
        assert!(rows.len() >= 2);
        let first = rows[0]["play"].clone();
        let change = |endgame: u32, change: SimChange| {
            report(&do_endgame_change(endgame, &format!("[{first}]"), change).unwrap())[0]["was"]
                .clone()
        };
        let endgame = make(&request).unwrap();
        assert_eq!(endgame_step(endgame, r#"{"ms":60000}"#), full);
        assert_eq!(change(endgame, SimChange::Pause), "running");
        let paused = endgame_step(endgame, r#"{"ms":60000}"#);
        assert_ne!(paused["play"], first);
        let listed = paused["candidates"].as_array().unwrap();
        assert_eq!(listed.last().unwrap()["play"], first, "{paused}");
        assert_eq!(change(endgame, SimChange::Resume), "paused");
        assert_eq!(
            endgame_step(endgame, r#"{"ms":60000}"#)["candidates"],
            full["candidates"]
        );
        do_endgame_free(endgame).unwrap();
        do_endgame_free(reference).unwrap();
        request["root_moves"] = serde_json::json!([report(PASS)]);
        do_endgame_free(make(&request).unwrap()).unwrap();
    }

    #[test]
    fn an_endgame_can_value_just_one_selected_root_play() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        for bag in 0..=2 {
            let others = &others[..7 + bag];
            let more = if bag == 2 {
                r#","model":"random_draws","exchanges":[0,0]"#
            } else {
                r#","model":"random_draws""#
            };
            let solve = if bag == 0 {
                r#"{"ms":60000,"first_moves_ms":60000}"#
            } else {
                r#"{"ms":60000}"#
            };
            let lexicon = format!("tiny-end-root-{bag}");
            let full = endgame_of(&lexicon, &rack, others, more).unwrap();
            let answer = endgame_step(full, solve);
            assert_eq!(answer["exact"], true, "{answer}");
            let candidates = answer["candidates"].as_array().unwrap();
            let chosen = candidates
                .iter()
                .rev()
                .find(|play| play["play"]["action"] == "play")
                .unwrap();
            assert!(candidates.len() > 1, "{answer}");
            let play = &chosen["play"];
            let root = format!(r#"{more},"root_moves":[{play}],"warm_from":{full}"#);
            let selected = endgame_of(&lexicon, &rack, others, &root).unwrap();
            let scoped = endgame_step(selected, solve);
            assert_eq!(scoped["exact"], true, "{scoped}");
            assert_eq!(scoped["play"], *play);
            assert_eq!(scoped["value"], chosen["value"]);
            assert_eq!(scoped["candidates"], serde_json::json!([chosen]));
            if bag == 2 {
                let full_rows = endgame_step(full, &format!(r#"{{"ms":0,"draws_of":{play}}}"#));
                let scoped_rows = endgame_step(selected, r#"{"ms":0,"draws_of":0}"#);
                let candidate = full_rows["candidates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|row| row["play"] == *play)
                    .unwrap();
                assert_eq!(scoped_rows["candidates"][0]["draws"], candidate["draws"]);
            }
            do_endgame_free(selected).unwrap();
            do_endgame_free(full).unwrap();
        }
    }

    #[test]
    fn an_empty_bags_step_takes_a_priority_without_first_moves_ms() {
        let solve = |step: &str| {
            let handle =
                endgame_of("tiny-end-priority-alone", &[S, E, A, T], &[A, T, E], "").unwrap();
            let answer = endgame_step(handle, step);
            do_endgame_free(handle).unwrap();
            answer
        };
        let plain = solve(r#"{"ms":60000}"#);
        let steered = solve(r#"{"ms":60000,"priority":[{"action":"exchange","tiles":[]}]}"#);
        assert_eq!(plain["exact"], true);
        for field in ["play", "value", "win", "exact"] {
            assert_eq!(steered[field], plain[field], "{field}");
        }
    }

    #[test]
    fn an_endgame_keeps_first_move_values_between_priority_steps() {
        let handle = endgame_of("tiny-end-priority-empty", &[S, E, A, T], &[A, T, E], "").unwrap();
        let plain = endgame_step(handle, r#"{"ms":0,"first_moves_ms":60000}"#);
        let candidates = plain["candidates"].as_array().unwrap();
        assert!(candidates.len() > 1);
        let pass = serde_json::json!({"action":"exchange","tiles":[]});
        let place = &candidates
            .iter()
            .find(|row| row["play"]["action"] == "play")
            .unwrap()["play"];
        for play in [&pass, place] {
            let request = serde_json::json!({"ms":0,"first_moves_ms":0,"priority":[play]});
            let changed = report(
                &do_endgame_step(
                    handle,
                    &endgame_step_request(&request.to_string()),
                    ticking,
                    held_bytes,
                )
                .unwrap(),
            );
            for old in candidates {
                assert!(changed["candidates"].as_array().unwrap().contains(old));
            }
        }
        let solved = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(solved["exact"], true);
        for old in candidates {
            assert!(solved["candidates"].as_array().unwrap().contains(old));
        }
        do_endgame_free(handle).unwrap();
    }

    #[test]
    fn a_one_tile_step_values_the_preferred_pending_move_first() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I];
        let pass = serde_json::json!({"action":"exchange","tiles":[]});
        let no_cuts = r#","model":"random_draws","exchanges":[0,0],"cuts":false"#;
        let (handle, answer) = first_timed_bag_move(
            || endgame_of("tiny-end-priority-bag", &rack, &others, no_cuts).unwrap(),
            |handle, ms| {
                let request = endgame_step_request(
                    &serde_json::json!({"ms":ms,"priority":[pass]}).to_string(),
                );
                report(&do_endgame_step(handle, &request, ticking, held_bytes).unwrap())
            },
        );
        assert_eq!(answer["candidates"][0]["play"], pass, "{answer}");
        let full = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(full["exact"], true);
        assert!(full["candidates"].as_array().unwrap().len() > 1);
        let reference = endgame_of("tiny-end-priority-reference", &rack, &others, no_cuts).unwrap();
        let reference_answer = endgame_step(reference, r#"{"ms":60000}"#);
        assert_eq!(full["candidates"], reference_answer["candidates"]);
        do_endgame_free(handle).unwrap();
        do_endgame_free(reference).unwrap();
    }

    #[test]
    fn an_endgame_refuses_invalid_root_plays_when_created() {
        let rack = [S, E, A, T];
        let others = [A, T, E];
        for (root, error) in [
            ("[]", "root_moves: expected 1 to 65534 plays"),
            (
                r#"[{"action":"exchange","tiles":[19]}]"#,
                "root_moves[0]: exchange is unavailable",
            ),
            (
                r#"[{"action":"play","down":false,"lane":2,"idx":5,"word":[-128,0],"score":0}]"#,
                "root_moves[0]: invalid blank tile",
            ),
            (
                r#"[{"action":"play","down":false,"lane":2,"idx":5,"word":[19,0],"score":2147483647}]"#,
                "root_moves[0]: score out of range",
            ),
        ] {
            let more = format!(r#","root_moves":{root}"#);
            let refused = endgame_of("tiny-end-root-invalid", &rack, &others, &more).unwrap_err();
            assert_eq!(refused, error);
        }
    }

    // a step refused for the answer it asks for is refused before its solve,
    // so the endgame is as it was
    #[test]
    fn a_refused_step_leaves_its_endgame_unsolved() {
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let handle = endgame_of("tiny-end-refused-step", &rack, &others, "").unwrap();
        let refused = do_endgame_step(
            handle,
            &endgame_step_request(r#"{"ms":60000,"draws_range":[0,1]}"#),
            ticking,
            held_bytes,
        )
        .unwrap_err();
        assert_eq!(
            refused,
            "draws_range: it pages draws_of's rows, so give draws_of"
        );
        let unsolved = endgame_step(handle, r#"{"ms":0}"#);
        assert_eq!(unsolved["exact"], false, "{unsolved}");
        assert_eq!(
            endgame_step(handle, r#"{"ms":0,"brief":true,"candidates_range":[0,1]}"#),
            endgame_step(handle, r#"{"ms":0,"candidates_range":[0,1]}"#)
        );
        assert_eq!(endgame_step(handle, r#"{"ms":60000}"#)["exact"], true);
        do_endgame_free(handle).unwrap();
    }

    // an empty bag asked for every first move's value: each exact, best first,
    // the first the answer's play and value, none worth more; with tiles in
    // the bag the asking is refused (candidates hold them already)
    #[test]
    fn an_endgame_values_every_first_move_when_asked() {
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let handle = endgame_of("tiny-end-first", &rack, &others, "").unwrap();
        let plain = endgame_step(handle, r#"{"ms":60000}"#);
        assert!(plain.get("candidates").is_none(), "{plain}");
        let answer = endgame_step(handle, r#"{"ms":0,"first_moves_ms":60000}"#);
        let candidates = answer["candidates"].as_array().unwrap();
        assert!(candidates.len() > 1, "{answer}");
        assert_eq!(candidates[0]["value"], answer["value"]);
        assert!(candidates.iter().all(|c| c["exact"] == true), "{answer}");
        let best = answer["value"].as_f64().unwrap();
        assert!(
            candidates
                .iter()
                .all(|c| c["value"].as_f64().unwrap() <= best),
            "{answer}"
        );
        for pair in candidates.windows(2) {
            assert!(pair[0]["value"].as_f64() >= pair[1]["value"].as_f64());
        }
        let bag = endgame_of(
            "tiny-end-first-bag",
            &[S, E, A, T, C, A, T],
            &[A, T, E, S, E, A, T, E],
            r#","model":"random_draws""#,
        )
        .unwrap();
        assert!(
            do_endgame_step(
                bag,
                &endgame_step_request(r#"{"ms":0,"first_moves_ms":1}"#),
                frozen,
                held_bytes
            )
            .is_err()
        );
    }

    // an empty bag: the other side holds the tiles unseen, and the answer is
    // wolges's own solve of the position, its line played from its first move
    #[test]
    fn an_endgame_answers_as_wolges_solves_it() {
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let handle = endgame_of("tiny-end-solve", &rack, &others, "").unwrap();
        // read before any step: nothing solved, the shape already whole
        let before = endgame_step(handle, r#"{"ms":0}"#);
        assert_eq!(
            before,
            serde_json::json!({"bag": 0, "steps": 0, "nodes": 0, "exact": false,
                "play": null, "spread": 0.0, "depth": 0, "line": [],
                "stopped": null})
        );
        let answer = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(answer["bag"], 0);
        assert_eq!(answer["steps"], 1);
        assert!(answer["nodes"].as_u64().unwrap() > 0, "{answer}");
        assert_eq!(answer["exact"], true);
        assert_eq!(answer["play"], answer["line"][0]["play"]);
        assert_eq!(answer["value"], answer["line"][0]["value"]);
        assert_eq!(answer["spread"], answer["value"]);

        // wolges's solver on the same position
        let Tables {
            kwg, game_config, ..
        } = tables("tiny-end-solve", "noleave", "CrosswordGame").unwrap();
        let mut kibitzer = kibitzer::Kibitzer::new();
        let board = serde_json::from_str::<Vec<Vec<i8>>>(&late_board(
            &rack.iter().chain(&others).copied().collect::<Vec<_>>(),
        ))
        .unwrap();
        kibitzer.prepare(&game_config, &rack, &board).unwrap();
        let vocab = movegen::Vocab::bare(&kwg.kwg);
        let mut solver =
            endgame::EndgameSolver::<kwg::Node24, kwg::Node24, true, u32, false, false>::with_generator(
                &game_config,
                &vocab,
                kwg.kwg.run_letters(),
                movegen::KurniaMoveGenerator::try_new(&game_config).unwrap(),
            )
            .unwrap();
        let mut sorted = rack.to_vec();
        sorted.sort_unstable();
        solver.init(&kibitzer.board_tiles, [&sorted, &others]);
        let value = solver.solve(0, &mut None).unwrap();
        assert_eq!(answer["value"].as_f64().unwrap(), points(value));

        // an exact answer stays: a later step solves nothing, and ms 0 reads
        // it
        assert_eq!(endgame_step(handle, r#"{"ms":1000}"#), answer);
        assert_eq!(endgame_step(handle, r#"{"ms":0}"#), answer);
        // an endgame keeps its own graph: one made before its lexicon is
        // evicted solves after it as the first did
        let again = endgame_of("tiny-end-solve", &rack, &others, "").unwrap();
        assert!(evict_kwg("tiny-end-solve".into()).unwrap());
        assert_eq!(endgame_step(again, r#"{"ms":60000}"#), answer);
        do_endgame_free(again).unwrap();
        do_endgame_free(handle).unwrap();
        for err in [
            do_endgame_step(
                handle,
                &endgame_step_request(r#"{"ms":1}"#),
                frozen,
                held_bytes,
            )
            .unwrap_err(),
            do_endgame_free(handle).unwrap_err(),
        ] {
            assert!(err.contains("freed"), "{err}");
        }
    }

    // prune_pays for one use answers as sim_new chooses, on an early board
    // (its own graph), one of a bag of about 15, and a late one (both a graph
    // pruned for it); none is refused
    #[test]
    fn prune_pays_for_one_use_as_a_sim_chooses() {
        const N: u8 = 14; // english tiles, in the alphabet's order
        const O: u8 = 15; // english tiles, in the alphabet's order
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        let mid = (racks.iter().copied())
            .chain([E, E, E, E, E, A, A, A, A, N])
            .chain([I; 6])
            .chain([O; 6])
            .collect::<Vec<_>>();
        for (board, late) in [
            (cat_board(), false),
            (late_board(&mid), true),
            (late_board(&racks), true),
        ] {
            let sim = sim_of("tiny-prune-pays", &board, "");
            let own = CACHED_KWG.read().unwrap()["tiny-prune-pays"].clone();
            let pruned = !std::sync::Arc::ptr_eq(&SIMS.lock().unwrap().live[&sim].kwg, &own);
            do_sim_free(sim).unwrap();
            let req = |uses: u64| {
                do_prune_pays(&format!(
                    r#"{{"rules":"CrosswordGame","board":{board},"uses":{uses}}}"#
                ))
            };
            assert_eq!(pruned, late);
            assert_eq!(req(1), Ok(late));
            assert_eq!(req(0), req(1));
        }
        forget_late_kwg("tiny-prune-pays").unwrap();
    }

    // build_kbwg's bytes, precached as a kbwg and given with pruned: true,
    // answer an endgame and a sim (classic and jumbled) as the lexicon whole
    // does, pruned by endgame_new and sim_new; a cap with no room refuses the
    // bytes, out of memory
    #[test]
    fn a_board_pruned_ahead_answers_as_one_pruned_by_the_request() {
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        for (rules, jumbled) in [("CrosswordGame", false), ("WordSmog", true)] {
            let lexicon = format!("tiny-ahead-{rules}");
            tiny_lexicon_for(&lexicon, jumbled);
            let board = late_board_of(rules, &racks);
            let build = format!(r#"{{"lexicon":"{lexicon}","rules":"{rules}","board":{board}"#);
            let bytes =
                do_build_kbwg(&format!(r#"{build},"max_memory_mb":null}}"#), held_bytes).unwrap();
            let pruned_key = format!("{lexicon}-pruned");
            let graph = Kwg::from_reader::<kwg::Node24>(bytes.len(), |at, piece| {
                piece.copy_from_slice(&bytes[at..at + piece.len()])
            })
            .unwrap();
            CACHED_KWG
                .write()
                .unwrap()
                .insert(pruned_key.clone(), CachedKwg::new(graph).into());
            let new = |lexicon: &str, more: &str| {
                do_endgame_new(
                    &endgame_new_request(&format!(
                        r#"{{"rack":{rack:?},"board":{board},"lexicon":"{lexicon}","rules":"{rules}","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0{more}}}"#
                    )),
                    held_bytes, no_page,
                )
                .unwrap()
            };
            let answer = |handle| {
                let answer = endgame_step(handle, r#"{"ms":60000}"#);
                do_endgame_free(handle).unwrap();
                answer
            };
            let whole = answer(new(&lexicon, ""));
            assert_eq!(
                answer(new(&pruned_key, r#","pruned":true"#)),
                whole,
                "{rules}"
            );
            let sim = |lexicon: &str, more: &str| {
                let sim = do_sim_new(&sim_new_request(&format!(
                    r#"{{"rack":{rack:?},"board":{board},"lexicon":"{lexicon}","leave":"noleave","rules":"{rules}","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"seed":7,"plies":2{more}}}"#
                )))
                .unwrap();
                do_sim_add(sim, &format!("[{PASS}]")).unwrap();
                let answer = step(sim, r#"{"iterations":8,"prune":false}"#);
                do_sim_free(sim).unwrap();
                answer
            };
            assert_eq!(
                sim(&pruned_key, r#","pruned":true"#),
                sim(&lexicon, ""),
                "{rules}"
            );
            let refused = do_build_kbwg(&format!(r#"{build},"max_memory_mb":1}}"#), || 1 << 20);
            assert_eq!(refused, Err(OUT_OF_MEMORY.to_string()), "{rules}");
            let none = do_build_kbwg(&format!(r#"{build},"max_memory_mb":0}}"#), none_held);
            assert_eq!(none, Err(OUT_OF_MEMORY.to_string()), "{rules}");
        }
    }

    // the same on the super board and under jumbled rules, on a graph of the
    // words' alphagrams: the answer is wolges's own solve of each
    #[test]
    fn an_endgame_answers_as_wolges_solves_it_on_super_and_jumbled_rules() {
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        for (rules, jumbled) in [("CrosswordGameSuper", false), ("WordSmog", true)] {
            let lexicon = format!("tiny-end-{rules}");
            tiny_lexicon_for(&lexicon, jumbled);
            let board = late_board_of(rules, &racks);
            let handle = do_endgame_new(
                &endgame_new_request(&format!(
                    r#"{{"rack":{rack:?},"board":{board},"lexicon":"{lexicon}","rules":"{rules}","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0}}"#
                )),
                held_bytes, no_page,
            )
            .unwrap();
            let answer = endgame_step(handle, r#"{"ms":60000}"#);
            assert_eq!(answer["exact"], true, "{rules}");
            assert_eq!(answer["play"], answer["line"][0]["play"], "{rules}");

            let Tables {
                kwg, game_config, ..
            } = tables(&lexicon, "noleave", rules).unwrap();
            let mut kibitzer = kibitzer::Kibitzer::new();
            let board = serde_json::from_str::<Vec<Vec<i8>>>(&board).unwrap();
            kibitzer.prepare(&game_config, &rack, &board).unwrap();
            let vocab = movegen::Vocab::bare(&kwg.kwg);
            let mut solver = endgame::EndgameSolver::<
                kwg::Node24,
                kwg::Node24,
                true,
                u32,
                false,
                false,
            >::with_generator(
                &game_config,
                &vocab,
                kwg.kwg.run_letters(),
                movegen::KurniaMoveGenerator::try_new(&game_config).unwrap(),
            )
            .unwrap();
            let mut sorted = rack.to_vec();
            sorted.sort_unstable();
            solver.init(&kibitzer.board_tiles, [&sorted, &others]);
            let value = solver.solve(0, &mut None).unwrap();
            assert_eq!(answer["value"].as_f64().unwrap(), points(value), "{rules}");
            do_endgame_free(handle).unwrap();
        }
    }

    // one tile in the bag: each tile it may be, weighed by how many of it are
    // unseen; the value is their weighted mean, the win their weighted share
    #[test]
    fn an_endgame_with_a_tile_in_the_bag_weighs_each_tile() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I];
        let handle =
            endgame_of("tiny-end-bag", &rack, &others, r#","model":"random_draws""#).unwrap();
        // read before any step: no depth searched, nothing to play, no gain,
        // and no win
        let before = endgame_step(handle, r#"{"ms":0}"#);
        assert_eq!(
            before,
            serde_json::json!({"bag": 1, "steps": 0, "nodes": 0, "exact": false,
                "play": null, "spread": 0.0, "depth": 0, "candidates": [],
                "endgames": 0, "depth_in_progress": null,
                "stopped": null})
        );
        let answer = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(answer["bag"], 1);
        assert_eq!(answer["exact"], true);
        // the endgames it searched and their nodes, and every move of its last
        // pass valued
        assert!(answer["endgames"].as_u64().unwrap() > 0, "{answer}");
        assert!(answer["nodes"].as_u64().unwrap() > 0, "{answer}");
        let moves = answer["moves"].as_array().unwrap();
        assert!(
            moves[1].as_u64().unwrap() > 0 && moves[0] == moves[1],
            "{answer}"
        );
        assert!(answer["depth"].as_i64().unwrap() >= 1, "{answer}");
        assert!(answer["play"].is_object(), "{answer}");
        let candidates = answer["candidates"].as_array().unwrap();
        assert!(!candidates.is_empty(), "{answer}");
        assert_eq!(candidates[0]["play"], answer["play"]);
        assert_eq!(candidates[0]["value"], answer["value"]);
        assert_eq!(candidates[0]["win"], answer["win"]);
        assert_eq!(candidates[0]["exact"], true, "{answer}");
        assert!(
            candidates
                .iter()
                .all(|candidate| candidate["deals"] == others.len()),
            "{answer}"
        );
        let drawn = endgame_step(handle, r#"{"ms":0,"draws_of":0}"#);
        let draws = drawn["candidates"][0]["draws"].as_array().unwrap();
        assert_eq!(drawn["candidates"][0]["draws_total"], draws.len());
        assert!(
            draws
                .iter()
                .all(|d| d["tiles"].as_array().unwrap().len() == 1)
        );
        let count = |t: &serde_json::Value| t["count"].as_f64().unwrap();
        let value = |t: &serde_json::Value| t["value"].as_f64().unwrap();
        let total = draws.iter().map(count).sum::<f64>();
        assert_eq!(total, others.len() as f64);
        let mean = draws.iter().map(|t| count(t) * value(t)).sum::<f64>() / total;
        assert!(
            (answer["value"].as_f64().unwrap() - mean).abs() < 0.001,
            "{answer}"
        );
        let won = draws
            .iter()
            .map(|t| count(t) * t["win"].as_f64().unwrap())
            .sum::<f64>()
            / total;
        assert!(
            (answer["win"].as_f64().unwrap() - won).abs() < 1e-6,
            "{answer}"
        );
        let paged = endgame_step(handle, r#"{"ms":0,"draws_of":0,"draws_range":[1,2]}"#);
        assert_eq!(paged["candidates"][0]["draws"][0], draws[1]);
        do_endgame_free(handle).unwrap();
        let empty = endgame_of("tiny-end-bag", &[S, E, A, T], &[A, T, E], "").unwrap();
        let plain = endgame_step(empty, r#"{"ms":60000}"#);
        assert_eq!(endgame_step(empty, r#"{"ms":0,"draws_of":0}"#), plain);
        assert_eq!(
            endgame_step(empty, r#"{"ms":0,"brief":true,"draws_of":0}"#),
            endgame_step(empty, r#"{"ms":0,"brief":true}"#)
        );
        do_endgame_free(empty).unwrap();
    }

    // tiles known to be on the opponent's rack, with a tile in the bag: the
    // bag never holds them, so each play keeps its draws but those of a known
    // tile, as they were, and its value is their weighted mean; known tiles
    // not all among the tiles unseen, or more than the opponent's rack holds,
    // are refused, and an empty bag does not read them
    #[test]
    fn a_pre_endgame_keeps_the_known_tiles_on_the_opponents_rack() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I];
        let more = |known: &str| {
            format!(r#","model":"random_draws","exchanges":[0,0],"cuts":false{known}"#)
        };
        let solve = |known: &str| {
            let handle = endgame_of("tiny-end-known", &rack, &others, &more(known)).unwrap();
            let mut answer = endgame_step(handle, r#"{"ms":60000}"#);
            assert_eq!(answer["exact"], true, "{answer}");
            answer["candidates"] = serde_json::Value::Array(with_draws(handle, &answer));
            do_endgame_free(handle).unwrap();
            answer
        };
        let blind = solve("");
        let knowing = solve(&format!(r#","known":[{E}]"#));
        // a candidate's draws in one order, those of an E left out when asked
        let draws = |candidate: &serde_json::Value, but_e: bool| {
            let mut rows = (candidate["draws"].as_array().unwrap().iter())
                .filter(|row| !but_e || row["tiles"] != serde_json::json!([E]))
                .map(|row| row.to_string())
                .collect::<Vec<_>>();
            rows.sort_unstable();
            rows
        };
        let before = blind["candidates"].as_array().unwrap();
        let after = knowing["candidates"].as_array().unwrap();
        assert_eq!(after.len(), before.len(), "{knowing}");
        let mut changed = false;
        for candidate in after {
            let was = (before.iter())
                .find(|was| was["play"] == candidate["play"])
                .unwrap();
            assert_eq!(draws(candidate, false), draws(was, true), "{candidate}");
            let rows = candidate["draws"].as_array().unwrap();
            let count = |row: &serde_json::Value| row["count"].as_f64().unwrap();
            let total = rows.iter().map(count).sum::<f64>();
            let mean = (rows.iter())
                .map(|row| count(row) * row["value"].as_f64().unwrap())
                .sum::<f64>()
                / total;
            let value = candidate["value"].as_f64().unwrap();
            assert!((value - mean).abs() < 0.001, "{candidate}");
            changed |= (value - was["value"].as_f64().unwrap()).abs() >= 0.001;
        }
        assert!(changed, "{blind} {knowing}");
        for (known, refused) in [
            (
                format!("[{A}]"),
                format!("known: [{A}] are not all among the tiles unseen"),
            ),
            (
                format!("[{E},{E}]"),
                format!("known: [{E}, {E}] are not all among the tiles unseen"),
            ),
            (
                format!("{others:?}"),
                format!(
                    "known: {} tiles, but the opponent's rack holds {}",
                    others.len(),
                    rack.len()
                ),
            ),
        ] {
            let asked = more(&format!(r#","known":{known}"#));
            let err = endgame_of("tiny-end-known", &rack, &others, &asked).unwrap_err();
            assert_eq!(err, refused);
        }
        let empty = endgame_of(
            "tiny-end-known",
            &[S, E, A, T],
            &[A, T, E],
            &format!(r#","known":[{S}]"#),
        );
        do_endgame_free(empty.unwrap()).unwrap();
    }

    // a range of the candidates reads the whole answer's from the first to
    // before the second, the rest of it the same, with the count of all; a
    // draws_of within the range comes with it; brief gives the range too
    #[test]
    fn a_range_of_candidates_reads_that_slice_of_the_whole() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let more = r#","model":"random_draws","exchanges":[0,0]"#;
        let handle = endgame_of("tiny-end-pages", &rack, &others, more).unwrap();
        let whole = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(whole["exact"], true, "{whole}");
        let all = whole["candidates"].as_array().unwrap();
        let n = all.len();
        assert!(n >= 3, "{whole}");
        for [from, to] in [
            [0, n],
            [0, 1],
            [1, 3],
            [n - 1, n + 5],
            [n + 2, n + 9],
            [2, 1],
        ] {
            let page = endgame_step(
                handle,
                &format!(r#"{{"ms":0,"candidates_range":[{from},{to}]}}"#),
            );
            let (from, to) = (from.min(n), to.min(n).max(from.min(n)));
            assert_eq!(page["candidates"].as_array().unwrap()[..], all[from..to]);
            assert_eq!(page["candidates_total"], n);
            let mut rest = page.as_object().unwrap().clone();
            rest.remove("candidates");
            rest.remove("candidates_total");
            let mut whole_rest = whole.as_object().unwrap().clone();
            whole_rest.remove("candidates");
            assert_eq!(rest, whole_rest);
        }
        let one = endgame_step(handle, r#"{"ms":0,"draws_of":1}"#);
        let paged = endgame_step(handle, r#"{"ms":0,"draws_of":1,"candidates_range":[1,2]}"#);
        assert_eq!(paged["candidates"][0], one["candidates"][1]);
        assert!(paged["candidates"][0]["draws"].is_array(), "{paged}");
        assert!(paged.get("drawn").is_none(), "{paged}");
        // a draws_of outside the range comes as drawn, with its index
        let first = endgame_step(handle, r#"{"ms":0,"draws_of":0}"#);
        let outside = endgame_step(handle, r#"{"ms":0,"draws_of":0,"candidates_range":[1,2]}"#);
        let mut drawn = outside["drawn"].clone();
        assert_eq!(
            drawn.as_object_mut().unwrap().remove("index"),
            Some(0.into())
        );
        assert_eq!(drawn, first["candidates"][0]);
        assert!(drawn["draws"].is_array(), "{outside}");
        assert_eq!(outside["candidates"][0], all[1]);
        // an empty range lists none, the one draws_of names still drawn
        let none = endgame_step(
            handle,
            r#"{"ms":0,"draws_of":1,"draws_range":[0,1],"candidates_range":[0,0]}"#,
        );
        assert_eq!(none["candidates"], serde_json::json!([]));
        assert_eq!(none["candidates_total"], n);
        assert_eq!(none["drawn"]["index"], 1);
        assert_eq!(none["drawn"]["draws"].as_array().unwrap().len(), 1);
        assert!(
            none["drawn"]["draws_total"].as_u64().unwrap() >= 1,
            "{none}"
        );
        // the whole answer as it was, after the pages
        assert_eq!(endgame_step(handle, r#"{"ms":0}"#), whole);
        assert_eq!(
            endgame_step(handle, r#"{"ms":0,"brief":true,"candidates_range":[0,1]}"#),
            endgame_step(handle, r#"{"ms":0,"candidates_range":[0,1]}"#)
        );
        do_endgame_free(handle).unwrap();
    }

    // draws_of a candidate's play reads as draws_of its index, the candidate
    // in the range asked or not; a play no candidate has is refused, named
    #[test]
    fn draws_of_a_play_reads_as_draws_of_its_index() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let more = r#","model":"random_draws","exchanges":[0,0]"#;
        let handle = endgame_of("tiny-end-by-play", &rack, &others, more).unwrap();
        let whole = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(whole["exact"], true, "{whole}");
        let all = whole["candidates"].as_array().unwrap();
        let n = all.len();
        assert!(n >= 3, "{whole}");
        for i in [0, 1, n - 1] {
            let play = &all[i]["play"];
            for more in [
                "",
                r#","candidates_range":[0,1]"#,
                r#","candidates_range":[1,3]"#,
                r#","draws_range":[0,1]"#,
            ] {
                let by_index = endgame_step(handle, &format!(r#"{{"ms":0,"draws_of":{i}{more}}}"#));
                let by_play =
                    endgame_step(handle, &format!(r#"{{"ms":0,"draws_of":{play}{more}}}"#));
                assert_eq!(by_play, by_index, "{i}{more}");
            }
        }
        // outside the range, the play's candidate comes as drawn
        let last = &all[n - 1]["play"];
        let outside = endgame_step(
            handle,
            &format!(r#"{{"ms":0,"draws_of":{last},"candidates_range":[0,1]}}"#),
        );
        assert_eq!(outside["drawn"]["index"], n - 1);
        assert!(outside["drawn"]["draws"].is_array(), "{outside}");
        // as the page reads it: no candidates, the play's drawn
        let page = endgame_step(
            handle,
            &format!(
                r#"{{"ms":0,"draws_of":{last},"draws_range":[0,1],"candidates_range":[0,0]}}"#
            ),
        );
        assert_eq!(page["candidates"], serde_json::json!([]));
        assert_eq!(page["drawn"]["index"], n - 1);
        assert_eq!(page["drawn"]["draws"].as_array().unwrap().len(), 1);
        let none = endgame_step_request(&format!(
            r#"{{"ms":0,"draws_of":{{"action":"exchange","tiles":[{J}]}}}}"#
        ));
        let refused = do_endgame_step(handle, &none, frozen, held_bytes).unwrap_err();
        assert!(
            refused.contains(r#"{"action":"exchange","tiles":[10]}"#),
            "{refused}"
        );
        do_endgame_free(handle).unwrap();
    }

    // two tiles in the bag with estimates asked for, and no limit: the answer
    // the steps end on is the one without them, every candidate exact; one
    // tile in the bag then searches as two do, and an empty bag ignores it
    #[test]
    fn an_endgame_asked_for_estimates_ends_as_one_without() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let solve = |more: &str| {
            let more = format!(r#","model":"random_draws","exchanges":[0,0]{more}"#);
            let handle = endgame_of("tiny-end-estimates", &rack, &others, &more).unwrap();
            let answer = endgame_step(handle, r#"{"ms":60000}"#);
            do_endgame_free(handle).unwrap();
            answer
        };
        let plain = solve("");
        let estimated = solve(r#","estimates":true"#);
        assert_eq!(estimated["exact"], true, "{estimated}");
        let one = endgame_of(
            "tiny-end-estimates",
            &rack,
            &others[1..],
            r#","model":"random_draws","exchanges":[0,0],"estimates":true"#,
        )
        .unwrap();
        let answer = endgame_step(one, r#"{"ms":60000}"#);
        assert_eq!(
            (answer["bag"].clone(), answer["exact"].clone()),
            (1.into(), true.into())
        );
        do_endgame_free(one).unwrap();
        for field in ["play", "value", "win", "draws", "candidates"] {
            assert_eq!(estimated[field], plain[field], "{field}");
        }
        let empty = endgame_of(
            "tiny-end-estimates",
            &[S, E, A, T],
            &[A, T, E],
            r#","estimates":true"#,
        );
        let empty = empty.unwrap();
        assert_eq!(endgame_step(empty, r#"{"ms":60000}"#)["exact"], true);
        do_endgame_free(empty).unwrap();
    }

    #[test]
    fn an_endgame_asked_for_cuts_answers_as_one_without() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let solve = |more: &str| {
            let more = format!(r#","model":"random_draws","exchanges":[0,0]{more}"#);
            let handle = endgame_of("tiny-end-cuts", &rack, &others, &more).unwrap();
            let answer = endgame_step(handle, r#"{"ms":60000}"#);
            do_endgame_free(handle).unwrap();
            answer
        };
        let plain = solve("");
        let cut = solve(r#","cuts":true"#);
        let whole = solve(r#","cuts":false"#);
        let null = solve(r#","cuts":null"#);
        for field in ["play", "value", "win"] {
            assert_eq!(cut[field], plain[field], "{field}");
            assert_eq!(whole[field], plain[field], "{field}");
        }
        let cut_values = |answer: &serde_json::Value| {
            (answer["candidates"].as_array().unwrap().iter())
                .filter(|candidate| candidate["cut"] == true)
                .map(|candidate| candidate["value"].is_null())
                .collect::<Vec<_>>()
        };
        assert!(cut_values(&whole).is_empty());
        for answer in [&plain, &null, &cut] {
            let cut_rows = cut_values(answer);
            assert!(!cut_rows.is_empty() && cut_rows.iter().all(|&null| null));
        }
        let empty = endgame_of(
            "tiny-end-cuts",
            &[S, E, A, T],
            &[A, T, E],
            r#","cuts":true"#,
        );
        let empty = empty.unwrap();
        assert_eq!(endgame_step(empty, r#"{"ms":60000}"#)["exact"], true);
        do_endgame_free(empty).unwrap();
    }

    // two tiles in the bag searched in two parts (a page's two workers): each
    // part says it is one, and each candidate's draws from both are the whole
    // search's; an empty bag ignores a part
    #[test]
    fn an_endgame_in_parts_draws_what_the_whole_does() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let solve = |part: &str| {
            let more = format!(r#","model":"random_draws","exchanges":[0,0]{part}"#);
            let handle = endgame_of("tiny-end-parts", &rack, &others, &more).unwrap();
            let mut answer = endgame_step(handle, r#"{"ms":60000}"#);
            answer["candidates"] = serde_json::Value::Array(with_draws(handle, &answer));
            do_endgame_free(handle).unwrap();
            answer
        };
        let whole = solve("");
        assert!(whole.get("part").is_none(), "{whole}");
        let parts = [solve(r#","part":[0,2]"#), solve(r#","part":[1,2]"#)];
        assert_eq!(parts[0]["part"], serde_json::json!([0, 2]));
        assert_eq!(parts[1]["part"], serde_json::json!([1, 2]));
        let mut merged = std::collections::BTreeMap::<String, Vec<String>>::new();
        for part in &parts {
            assert_eq!(part["exact"], true, "{part}");
            for candidate in part["candidates"].as_array().unwrap() {
                let at = merged.entry(candidate["play"].to_string()).or_default();
                for draw in candidate["draws"].as_array().unwrap() {
                    at.push(draw.to_string());
                }
            }
        }
        let candidates = whole["candidates"].as_array().unwrap();
        assert_eq!(merged.len(), candidates.len(), "{whole}");
        for candidate in candidates {
            let mut want = (candidate["draws"].as_array().unwrap().iter())
                .map(|draw| draw.to_string())
                .collect::<Vec<_>>();
            let mut got = merged.remove(&candidate["play"].to_string()).unwrap();
            want.sort_unstable();
            got.sort_unstable();
            assert_eq!(got, want, "{candidate}");
        }
        let empty = endgame_of(
            "tiny-end-parts",
            &[S, E, A, T],
            &[A, T, E],
            r#","part":[0,2]"#,
        );
        let empty = empty.unwrap();
        assert_eq!(endgame_step(empty, r#"{"ms":60000}"#)["exact"], true);
        do_endgame_free(empty).unwrap();
        // a part past the last is refused with wolges's message, unquoted
        let more = r#","model":"random_draws","exchanges":[0,0],"part":[2,2]"#;
        assert_eq!(
            endgame_of("tiny-end-parts", &rack, &others, more).unwrap_err(),
            "part: k below n, found 2 of 2"
        );
    }

    // endgame_bag_orders: each play's class lists its grouped bag orders once,
    // their counts summing to bag_orders, the orders a play wins (a tie half)
    // being bag_orders_won where its win is the share of orders it wins (the
    // determinized and reply models), and a page is the whole list's part;
    // endgame_line of a play's first order ends as its result says
    #[test]
    fn an_endgames_bag_orders_list_each_grouped_order_once() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        for model in ["determinized", "adversarial", "cooperative"] {
            let more = format!(r#","model":"{model}","exchanges":[0,0],"cuts":false"#);
            let handle = endgame_of("tiny-end-bag2", &rack, &others, &more).unwrap();
            let answer = endgame_step(handle, r#"{"ms":null}"#);
            let candidates = answer["candidates"].as_array().unwrap();
            let plays = (0..candidates.len()).collect::<Vec<_>>();
            let asked = |plays: &[usize], from: usize, count: Option<usize>| {
                let count = count.map_or("null".to_string(), |count| count.to_string());
                let req =
                    format!(r#"{{"plays":{plays:?},"from":{from},"count":{count},"ms":null}}"#);
                report(&do_endgame_bag_orders(handle, &req, frozen, held_bytes).unwrap())
            };
            let all = asked(&plays, 0, None);
            let classes = all["classes"].as_array().unwrap();
            for (i, played) in all["plays"].as_array().unwrap().iter().enumerate() {
                assert_eq!(played["index"], i);
                let class = (classes.iter())
                    .find(|class| class["tiles"] == played["tiles"])
                    .unwrap();
                let orders = class["orders"].as_array().unwrap();
                let results = played["results"].as_str().unwrap().as_bytes();
                assert_eq!(orders.len(), class["total"].as_u64().unwrap() as usize);
                assert_eq!(results.len(), orders.len(), "{model} {i}");
                assert_eq!(played["margins"].as_array().unwrap().len(), orders.len());
                let (mut counted, mut won) = (0, 0.0);
                for (order, &result) in orders.iter().zip(results) {
                    let count = order["count"].as_u64().unwrap();
                    counted += count;
                    won += match result {
                        b'W' => count as f64,
                        b'T' => count as f64 / 2.0,
                        _ => 0.0,
                    };
                }
                let candidate = &candidates[i];
                assert_eq!(counted, candidate["bag_orders"].as_u64().unwrap());
                let listed = candidate["bag_orders_won"].as_f64().unwrap();
                assert!((won - listed).abs() < 1e-9, "{model} {i}: {won} {listed}");
                // under a reply model each model's results too, and its orders
                // won (a tie half) as the candidate says, exactly
                if model != "determinized" {
                    for name in ["adversarial", "cooperative"] {
                        let field = |what: &str| played[format!("{what}_{name}")].clone();
                        let results = field("results").as_str().unwrap().as_bytes().to_vec();
                        assert_eq!(results.len(), orders.len(), "{model} {i} {name}");
                        let margins = field("margins").as_array().unwrap().len();
                        assert_eq!(margins, orders.len(), "{model} {i} {name}");
                        let won = (orders.iter().zip(&results))
                            .map(|(order, &result)| {
                                let count = order["count"].as_u64().unwrap() as f64;
                                match result {
                                    b'W' => count,
                                    b'T' => count / 2.0,
                                    _ => 0.0,
                                }
                            })
                            .sum::<f64>();
                        let listed = candidate[format!("bag_orders_won_{name}")].as_f64();
                        assert_eq!(listed, Some(won), "{model} {i} {name}");
                    }
                }
                // the first order's line
                let order = (orders[0]["groups"].as_array().unwrap().iter())
                    .flat_map(|group| group.as_array().unwrap().clone())
                    .collect::<Vec<_>>();
                let req = serde_json::json!({
                    "play": candidate["play"],
                    "order": order,
                    "ms": null,
                });
                let line = do_endgame_line(handle, &req.to_string(), frozen, held_bytes);
                let line = report(&line.unwrap());
                let outcome = match results[0] {
                    b'W' => "win",
                    b'T' => "draw",
                    _ => "loss",
                };
                assert_eq!(line["outcome"], outcome, "{model} {i}");
            }
            // its fields in the frozen order, and a request's field missing or
            // of another type refused as serde_json refuses one
            let raw = do_endgame_bag_orders(
                handle,
                r#"{"plays":[0],"from":0,"count":1,"ms":null}"#,
                frozen,
                held_bytes,
            )
            .unwrap();
            for shape in [
                r#"{"classes":[{"tiles":"#,
                r#","total":"#,
                r#","orders":[{"groups":[["#,
                r#"],"count":"#,
                r#"]}],"plays":[{"index":0,"tiles":"#,
                r#","results":""#,
                r#"","margins":["#,
                r#"]}],"stopped":null}"#,
            ] {
                assert!(raw.contains(shape), "{raw}");
            }
            // a page of the first play's
            let page = asked(&[0], 1, Some(1));
            let whole = all["plays"][0]["results"].as_str().unwrap();
            assert_eq!(page["plays"][0]["results"], whole[1..2]);
            let class = &page["classes"][0];
            let listed = (classes.iter())
                .find(|listed| listed["tiles"] == class["tiles"])
                .unwrap();
            assert_eq!(class["orders"][0], listed["orders"][1]);
            do_endgame_free(handle).unwrap();
        }
    }

    // endgame_bag_orders walks within the ms asked: past it, the orders not
    // yet walked read "?" (margin 0) and the answer says stopped; asked again
    // with none, the walk goes on to every order, as a walk never stopped
    // gives
    #[test]
    fn an_endgames_bag_orders_stop_at_the_time_asked_and_go_on() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let more = r#","model":"determinized","exchanges":[0,0],"cuts":false"#;
        let asked = |handle: u32, ms: &str, clock: endgame::Clock| {
            let req = format!(r#"{{"plays":[0],"from":0,"count":null,"ms":{ms}}}"#);
            report(&do_endgame_bag_orders(handle, &req, clock, held_bytes).unwrap())
        };
        // a step stopped at once, so that the walk searches its lines itself
        let begun = |handle: u32| {
            let req = endgame_step_request(r#"{"ms":1}"#);
            do_endgame_step(handle, &req, ticking, held_bytes).unwrap();
        };
        let whole = endgame_of("tiny-end-bag2", &rack, &others, more).unwrap();
        begun(whole);
        let all = asked(whole, "null", frozen);
        assert!(all["stopped"].is_null(), "{all}");
        let handle = endgame_of("tiny-end-bag2", &rack, &others, more).unwrap();
        begun(handle);
        let part = asked(handle, "1", ticking);
        assert_eq!(part["stopped"], "time", "{part}");
        let played = &part["plays"][0];
        let results = played["results"].as_str().unwrap();
        assert!(results.contains('?'), "{part}");
        let margins = played["margins"].as_array().unwrap();
        for (result, margin) in results.chars().zip(margins) {
            assert!(result != '?' || margin == 0.0, "{part}");
        }
        let rest = asked(handle, "null", frozen);
        assert!(rest["stopped"].is_null(), "{rest}");
        assert_eq!(rest["plays"], all["plays"]);
        do_endgame_free(whole).unwrap();
        do_endgame_free(handle).unwrap();
    }

    // an endgame whose step reached its cap on a page whose memory grew past
    // the cap (as memory.size, which never shrinks, does), freed: a new
    // endgame under the same cap is made and solves, what the freed one left
    // within the page the new one's to take; every measure fixed, so the
    // tests running beside it, which share the program's count of bytes held,
    // cannot move it, and the page all memory, so the room their growths
    // reserve in the program's count cannot take the new one's
    #[test]
    fn a_freed_endgame_leaves_the_pages_memory_to_the_next() {
        // the page's memory, grown past the cap of 4 MiB and kept so
        fn grown() -> usize {
            usize::MAX
        }
        // the bytes held, as the step's cap reads them: the page's whole
        fn over() -> usize {
            usize::MAX
        }
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        tiny_lexicon("tiny-end-page");
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        let req = endgame_new_request(&format!(
            r#"{{"rack":{rack:?},"board":{},"lexicon":"tiny-end-page","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0,"model":"determinized","exchanges":[0,0],"cuts":false,"max_memory_mb":4}}"#,
            late_board(&racks)
        ));
        let handle = do_endgame_new(&req, none_held, grown).unwrap();
        let step = do_endgame_step(
            handle,
            &endgame_step_request(r#"{"ms":null}"#),
            frozen,
            over,
        );
        assert_eq!(report(&step.unwrap())["stopped"], "memory");
        do_endgame_free(handle).unwrap();
        // the freed endgame's bytes given back: the new one holds none yet
        let again = do_endgame_new(&req, none_held, grown).unwrap();
        let step = do_endgame_step(
            again,
            &endgame_step_request(r#"{"ms":null}"#),
            frozen,
            none_held,
        );
        let answer = report(&step.unwrap());
        assert_eq!(answer["exact"], true, "{answer}");
        do_endgame_free(again).unwrap();
    }

    // two tiles in the bag: the answer is wolges's own search of the position
    // (random_draws; info sets is taken the same way, but its search of even
    // this position is too long for a test), each set of tiles the bag may
    // hold with its deals, and every play valued, the answer's first
    #[test]
    fn an_endgame_with_two_tiles_in_the_bag_is_wolges_s_search() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J];
        let more = r#","model":"info_sets","exchanges":[0,0],"cuts":false"#;
        let handle = endgame_of("tiny-end-bag2", &rack, &others, more).unwrap();
        assert_eq!(endgame_step(handle, r#"{"ms":0}"#)["bag"], 2);
        do_endgame_free(handle).unwrap();
        let (name, model) = ("random_draws", endgame::PegModel::RandomDraws);
        let more = format!(r#","model":"{name}","exchanges":[0,0],"cuts":false"#);
        let handle = endgame_of("tiny-end-bag2", &rack, &others, &more).unwrap();
        let before = endgame_step(handle, r#"{"ms":0}"#);
        assert_eq!(
            before,
            serde_json::json!({"bag": 2, "steps": 0, "nodes": 0, "exact": false,
                    "play": null, "spread": 0.0, "depth": 0,
                    "candidates": [], "endgames": 0,
                    "depth_in_progress": null, "stopped": null}),
            "{name}"
        );
        let answer = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(answer["bag"], 2, "{name}");
        assert_eq!(answer["exact"], true, "{name}");
        assert!(answer["endgames"].as_u64().unwrap() > 0, "{name}: {answer}");
        assert!(answer["nodes"].as_u64().unwrap() > 0, "{name}: {answer}");
        let plain = answer["candidates"].as_array().unwrap();
        assert!(
            plain.iter().all(|c| c.get("draws").is_none()),
            "{name}: {answer}"
        );
        let candidates = &with_draws(handle, &answer);
        let past = endgame_step_request(&format!(r#"{{"ms":0,"draws_of":{}}}"#, candidates.len()));
        assert!(
            do_endgame_step(handle, &past, frozen, held_bytes).is_err(),
            "{name}"
        );
        let whole = candidates[0]["draws"].as_array().unwrap();
        let page = endgame_step(handle, r#"{"ms":0,"draws_of":0,"draws_range":[1,2]}"#);
        let page = &page["candidates"][0];
        assert_eq!(page["draws"].as_array().unwrap()[..], whole[1..2], "{name}");
        assert_eq!(page["draws_total"], whole.len(), "{name}");
        let past = format!(
            r#"{{"ms":0,"draws_of":0,"draws_range":[{0},{0}]}}"#,
            whole.len() + 1
        );
        let past = endgame_step(handle, &past);
        assert_eq!(
            past["candidates"][0]["draws"],
            serde_json::json!([]),
            "{name}"
        );
        let alone = endgame_step_request(r#"{"ms":0,"draws_range":[0,1]}"#);
        assert!(do_endgame_step(handle, &alone, frozen, held_bytes).is_err());
        let brief = endgame_step(handle, r#"{"ms":0,"brief":true}"#);
        let mut state = answer.clone();
        for key in ["candidates", "draws", "tiles", "line"] {
            state.as_object_mut().unwrap().remove(key);
        }
        assert_eq!(brief, state, "{name}");
        assert_eq!(
            endgame_step(handle, r#"{"ms":0,"brief":true,"draws_of":0}"#),
            endgame_step(handle, r#"{"ms":0,"draws_of":0}"#),
            "{name}"
        );
        assert_eq!(answer["play"], candidates[0]["play"], "{name}");
        assert_eq!(answer["value"], candidates[0]["value"], "{name}");
        assert_eq!(answer["win"], candidates[0]["win"], "{name}");
        let all = candidates.len() as u64;
        assert_eq!(answer["moves"], serde_json::json!([all, all]), "{name}");
        assert!(answer.get("draws").is_none(), "{name}: {answer}");
        let draws = candidates[0]["draws"].as_array().unwrap();
        assert!(
            draws
                .iter()
                .all(|d| d["tiles"].as_array().unwrap().len() == 2),
            "{name}: {answer}"
        );
        // every candidate with its own draws, each with its chance to win,
        // the chances making the candidate's win
        for candidate in candidates {
            let own = candidate["draws"].as_array().unwrap();
            assert_eq!(own.len(), draws.len(), "{name}: {candidate}");
            assert_eq!(candidate["exact"], true, "{name}: {candidate}");
            let total = own
                .iter()
                .map(|d| d["count"].as_f64().unwrap())
                .sum::<f64>();
            let won = (own.iter())
                .map(|d| {
                    let win = d["win"].as_f64().unwrap();
                    assert!((0.0..=1.0).contains(&win), "{name}: {candidate}");
                    d["count"].as_f64().unwrap() * win
                })
                .sum::<f64>();
            assert!(
                (won / total - candidate["win"].as_f64().unwrap()).abs() < 1e-9,
                "{name}: {candidate}"
            );
            assert_eq!(
                candidate["deals"].as_f64(),
                Some(total),
                "{name}: {candidate}"
            );
            // under each set, the draws the play makes from it (random_draws),
            // their deals within the set, their gains, and their chances
            // making it; a pass draws nothing
            let passes = candidate["play"]["action"] == "exchange"
                && candidate["play"]["tiles"]
                    .as_array()
                    .is_some_and(Vec::is_empty);
            for row in own {
                if passes {
                    assert!(row.get("drawn").is_none(), "{name}: {row}");
                    continue;
                }
                let drawn = row["drawn"].as_array().unwrap();
                assert!(!drawn.is_empty(), "{name}: {row}");
                let deals = drawn
                    .iter()
                    .map(|d| d["count"].as_f64().unwrap())
                    .sum::<f64>();
                let gain = (drawn.iter())
                    .map(|d| d["count"].as_f64().unwrap() * d["value"].as_f64().unwrap())
                    .sum::<f64>()
                    / deals;
                let chance = (drawn.iter())
                    .map(|d| d["count"].as_f64().unwrap() * d["win"].as_f64().unwrap())
                    .sum::<f64>()
                    / deals;
                assert!(
                    (gain - row["value"].as_f64().unwrap()).abs() < 0.002,
                    "{name}: {row}"
                );
                assert!(
                    (chance - row["win"].as_f64().unwrap()).abs() < 1e-9,
                    "{name}: {row}"
                );
            }
        }

        // wolges's search on the same position
        let Tables {
            kwg, game_config, ..
        } = tables("tiny-end-bag2", "noleave", "CrosswordGame").unwrap();
        let mut kibitzer = kibitzer::Kibitzer::new();
        let board = serde_json::from_str::<Vec<Vec<i8>>>(&late_board(
            &rack.iter().chain(&others).copied().collect::<Vec<_>>(),
        ))
        .unwrap();
        kibitzer.prepare(&game_config, &rack, &board).unwrap();
        let vocab = movegen::Vocab::bare(&kwg.kwg);
        let mut solver =
            endgame::EndgameSolver::<kwg::Node24, kwg::Node24, true, u32, false, false>::with_generator(
                &game_config,
                &vocab,
                kwg.kwg.run_letters(),
                movegen::KurniaMoveGenerator::try_new(&game_config).unwrap(),
            )
            .unwrap();
        let mut sorted = rack.to_vec();
        sorted.sort_unstable();
        let mut progress = endgame::PegBagProgress::new(
            &game_config,
            endgame::PegBagPosition {
                mover: 0,
                board: kibitzer.board_tiles.clone(),
                mover_rack: sorted,
                unseen_tally: kibitzer.available_tally.clone(),
                bag_size: 2,
                score_diff: equity::Equity::ZERO,
                scoreless: [0, 0],
                exchanges: [0, 0],
                model,
                opponent_known: Vec::new(),
            },
            endgame::PegBagChoices {
                part: (0, 1),
                estimates: false,
                cuts: true,
                mover_unknown: 0,
                roots: endgame::PegBagRoots::Every,
            },
        )
        .unwrap();
        let result = solver
            .resume_peg(&mut progress, &endgame::Limits::NONE, 1, &[])
            .unwrap()
            .unwrap();
        let play: kibitzer::JsonPlay = result.best_move.as_ref().unwrap().into();
        assert_eq!(
            answer["play"],
            serde_json::to_value(&play).unwrap(),
            "{name}"
        );
        assert_eq!(answer["win"].as_f64().unwrap(), result.win_pct, "{name}");
        assert_eq!(
            answer["value"].as_f64().unwrap(),
            points(result.expected_margin),
            "{name}"
        );
        assert_eq!(draws.len(), progress.splits().0, "{name}");
        do_endgame_free(handle).unwrap();
    }

    // a clock that moves a millisecond each time its thread reads it
    fn ticking() -> std::time::Duration {
        thread_local! {
            static READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        }
        std::time::Duration::from_millis(READS.replace(READS.get() + 1))
    }

    // an empty bag's steps, each 64 reads of the clock, deepen on from the
    // depth the steps before finished: never a shallower one, and the steps
    // end with the endgame's own value. Steps that each began at depth 1 again
    // spent their reads walking the depths done and never got past them
    #[test]
    fn an_empty_bags_steps_deepen_on_from_the_depth_finished() {
        let (rack, others) = ([S, E, A, T, C, A, T], [A, T, E, S, E, A, T]);
        let handle = endgame_of("tiny-end-deepen", &rack, &others, "").unwrap();
        let whole = endgame_of("tiny-end-deepen", &rack, &others, "").unwrap();
        let exact = endgame_step(whole, r#"{"ms":60000}"#);
        assert_eq!(exact["exact"], true);
        let mut finished = 0;
        let mut nodes = 0;
        for step in 1.. {
            assert!(step <= 1000, "the steps did not end in a thousand");
            let answer = report(
                &do_endgame_step(
                    handle,
                    &endgame_step_request(r#"{"ms":64}"#),
                    ticking,
                    held_bytes,
                )
                .unwrap(),
            );
            // no step searches fewer nodes, whether its answer is taken or
            // not (one may spend its reads growing the table)
            let now = answer["nodes"].as_u64().unwrap();
            assert!(now >= nodes, "step {step}: {now} nodes after {nodes}");
            nodes = now;
            if answer["exact"] == true {
                assert_eq!(answer["value"], exact["value"]);
                assert!(step > 2, "{step} steps");
                break;
            }
            let endgames = ENDGAMES.lock().unwrap();
            let (depth, _) = endgames.live[&handle].finished.unwrap();
            assert!(
                depth >= finished,
                "step {step}: depth {depth} after {finished}"
            );
            assert_eq!(answer["depth"], depth, "step {step}");
            finished = depth;
        }
        do_endgame_free(handle).unwrap();
        do_endgame_free(whole).unwrap();
    }

    // a tile in the bag, the search stepped: each step's answer counts more
    // endgames and nodes, and says how many moves the pass under way has
    // valued, of all, some step stopping partway through a pass; a last step
    // with no time limit ends the search, every move of its pass valued
    #[test]
    fn a_tile_in_the_bags_steps_count_their_endgames_and_nodes() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I];
        let handle = endgame_of(
            "tiny-end-bag-steps",
            &rack,
            &others,
            r#","model":"random_draws""#,
        )
        .unwrap();
        let (mut endgames, mut nodes, mut partway) = (0, 0, false);
        let mut counted = |answer: &serde_json::Value| {
            let (now_endgames, now_nodes) = (
                answer["endgames"].as_u64().unwrap(),
                answer["nodes"].as_u64().unwrap(),
            );
            assert!(now_endgames > endgames, "{answer}");
            assert!(now_nodes > nodes, "{answer}");
            (endgames, nodes) = (now_endgames, now_nodes);
            let moves = answer["moves"].as_array().unwrap();
            let (valued, of) = (moves[0].as_u64().unwrap(), moves[1].as_u64().unwrap());
            assert!(valued <= of && of > 0, "{answer}");
            partway |= valued < of;
            (valued, of)
        };
        for _ in 0..50 {
            let answer = report(
                &do_endgame_step(
                    handle,
                    &endgame_step_request(r#"{"ms":4}"#),
                    ticking,
                    held_bytes,
                )
                .unwrap(),
            );
            assert_eq!(answer["exact"], false, "{answer}");
            counted(&answer);
        }
        let answer = endgame_step(handle, r#"{"ms":60000}"#);
        assert_eq!(answer["exact"], true, "{answer}");
        let (valued, of) = counted(&answer);
        assert_eq!(valued, of);
        assert!(partway, "no step stopped partway through a pass");
        do_endgame_free(handle).unwrap();
    }

    // an empty bag's answer gives way to a step's only when that is exact,
    // deeper, or at its depth worth more, so a step that stopped sooner than
    // one before it leaves the deeper answer
    #[test]
    fn an_empty_bags_answer_gives_way_only_to_a_better_one() {
        let answer = |exact: bool, depth: i8, value: f64| EndgameAnswer {
            stopped: None,
            part: None,
            out_of_memory_in: None,
            bag: 0,
            steps: 1,
            nodes: 0,
            exact,
            play: Some(kibitzer::JsonPlay::Exchange {
                tiles: Vec::new().into(),
            }),
            value: Some(value),
            spread: value,
            depth: Some(depth),
            line: Some(Vec::new()),
            win: None,
            candidates: None,
            endgames: None,
            moves: None,
            depth_in_progress: None,
        };
        let held = answer(false, 3, 5.0);
        assert!(held.gives_way_to(&answer(false, 4, -9.0)), "deeper");
        assert!(held.gives_way_to(&answer(false, 3, 6.0)), "worth more");
        assert!(held.gives_way_to(&answer(true, 2, 1.0)), "exact");
        assert!(!held.gives_way_to(&answer(false, 3, 5.0)), "the same");
        assert!(!held.gives_way_to(&answer(false, 3, 4.0)), "worth less");
        assert!(!held.gives_way_to(&answer(false, 2, 9.0)), "shallower");
        let mut none = answer(false, 0, 0.0);
        none.play = None;
        none.value = None;
        assert!(none.gives_way_to(&answer(false, 1, -3.0)), "no answer yet");
        // an exact answer from a shallower search than the one held keeps the
        // deeper depth; a step that does not give way counts its step
        let mut held = answer(false, 5, 19.0);
        held.take(answer(true, 3, 19.0), false);
        assert!(held.exact, "the exact answer taken");
        assert_eq!(held.depth, Some(5), "the depth fell");
        let mut steps = answer(false, 5, 19.0);
        steps.take(
            EndgameAnswer {
                steps: 7,
                nodes: 99,
                ..answer(false, 4, 30.0)
            },
            false,
        );
        assert_eq!(
            (steps.depth, steps.value, steps.steps, steps.nodes),
            (Some(5), Some(19.0), 7, 99)
        );
        // with a tile in the bag every step's answer is taken, its depth never
        // below the one before
        let mut in_bag = answer(false, 2, 1.0);
        in_bag.take(answer(false, 1, 2.0), true);
        assert_eq!((in_bag.depth, in_bag.value), (Some(2), Some(2.0)));
    }

    // a request that gives no memory caps none, the table growing until the
    // page refuses it more; one that gives MiB caps that many
    #[test]
    fn an_endgame_caps_its_memory_only_when_asked() {
        for (more, cap) in [
            ("", None),
            (r#","max_memory_mb":300"#, Some(300 << 20)),
            (
                r#","max_memory_mb":4096"#,
                Some(4096usize.saturating_mul(1 << 20)),
            ),
            (
                &format!(r#","max_memory_mb":{}"#, usize::MAX)[..],
                Some(usize::MAX),
            ),
        ] {
            let handle = endgame_of("tiny-end-cap", &[S], &[A, T], more).unwrap();
            let max_memory = ENDGAMES.lock().unwrap().live[&handle].max_memory;
            assert_eq!(max_memory, cap, "{more}");
            do_endgame_free(handle).unwrap();
        }
    }

    // a step says it is out of memory exactly when it stops short of exact
    // holding its cap (1 MiB, less than a buffer kept while it steps holds,
    // whatever other tests hold), in an empty bag's search and in a
    // pre-endgame's; one with no cap never says so
    #[test]
    fn an_endgame_step_says_when_it_is_out_of_memory() {
        let cases = [
            (&[S, E, A, T][..], &[A, T, E][..], ""),
            (
                &[S, B, D, F, G, H, I][..],
                &[E, S, B, D, F, G, H, I, J][..],
                r#","model":"random_draws","exchanges":[0,0]"#,
            ),
        ];
        // a reading of 2 MiB held, past the 1 MiB cap
        let over = || 2 << 20;
        for (rack, others, model) in cases {
            for (cap, out) in [("", false), (r#","max_memory_mb":1"#, true)] {
                let more = format!("{model}{cap}");
                let handle = endgame_of("tiny-end-oom", rack, others, &more).unwrap();
                let answer = report(
                    &do_endgame_step(
                        handle,
                        &endgame_step_request(r#"{"ms":60000}"#),
                        frozen,
                        over,
                    )
                    .unwrap(),
                );
                let short = answer["exact"] == false;
                assert_eq!(
                    answer["stopped"] == "memory",
                    out && short,
                    "{more}: {answer}"
                );
                do_endgame_free(handle).unwrap();
            }
        }
    }

    // an endgame made under a cap prunes its graph within it: with the
    // program holding all but a byte of the cap the prune has no room, and the
    // endgame takes its lexicon's own graph instead (a pre-endgame, whose own
    // splits have no room either, is out of memory); holding nothing, it takes
    // the pruned one. Either way its answer is the one with no cap
    #[test]
    fn an_endgame_whose_prune_has_no_room_solves_on_its_lexicon() {
        let cases = [
            (&[S, E, A, T][..], &[A, T, E][..], ""),
            (
                &[S, B, D, F, G, H, I][..],
                &[E, S, B, D, F, G, H, I, J][..],
                r#","model":"random_draws","exchanges":[0,0]"#,
            ),
        ];
        let lexicon = "tiny-end-new-room";
        tiny_lexicon(lexicon);
        for (rack, others, model) in cases {
            let racks = rack.iter().chain(others).copied().collect::<Vec<_>>();
            let req = |more: &str| {
                endgame_new_request(&format!(
                    r#"{{"rack":{rack:?},"board":{},"lexicon":"{lexicon}","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0{model}{more}}}"#,
                    late_board(&racks)
                ))
            };
            let free = do_endgame_new(&req(""), held_bytes, no_page).unwrap();
            let free_answer = endgame_step(free, r#"{"ms":60000}"#);
            do_endgame_free(free).unwrap();
            for (held, on_lexicon) in [((1 << 20) - 1, true), (0, false)] {
                FAKE_HELD.with(|fake| fake.set(held));
                let capped = do_endgame_new(&req(r#","max_memory_mb":1"#), fake_held, no_page);
                // a pre-endgame's own splits (the position, not the prune)
                // have no room either: out of memory
                if on_lexicon && !model.is_empty() {
                    assert_eq!(capped, Err(OUT_OF_MEMORY.to_string()), "{model}");
                    continue;
                }
                let capped = capped.unwrap();
                let graph = matches!(
                    *ENDGAMES.lock().unwrap().live[&capped].kwg,
                    EndgameGraph::Lexicon(..)
                );
                assert_eq!(graph, on_lexicon, "{model} {held}");
                FAKE_HELD.with(|fake| fake.set(0));
                let capped_answer = report(
                    &do_endgame_step(
                        capped,
                        &endgame_step_request(r#"{"ms":60000}"#),
                        frozen,
                        fake_held,
                    )
                    .unwrap(),
                );
                assert_eq!(capped_answer, free_answer, "{model} {held}");
                do_endgame_free(capped).unwrap();
            }
        }
    }

    std::thread_local! {
        // the bytes fake_held says this thread's program holds
        static FAKE_HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    // an endgame's memory read as FAKE_HELD, whatever the allocator holds
    fn fake_held() -> usize {
        FAKE_HELD.with(std::cell::Cell::get)
    }

    // a pre-endgame step whose cap (1 MiB) leaves no room at all takes none:
    // it answers out of memory with no move valued and no root list kept
    // (moves null), and once the room is there it answers as a step with no
    // cap does
    #[test]
    fn a_pre_endgame_step_with_no_room_takes_none() {
        let (rack, others) = ([S, B, D, F, G, H, I], [E, S, B, D, F, G, H, I, J]);
        let model = r#","model":"random_draws","exchanges":[0,0]"#;
        let lexicon = "tiny-end-no-room";
        let free = endgame_of(lexicon, &rack, &others, model).unwrap();
        let free_answer = endgame_step(free, r#"{"ms":60000}"#);
        do_endgame_free(free).unwrap();
        let capped = format!(r#"{model},"max_memory_mb":1"#);
        let handle = endgame_of(lexicon, &rack, &others, &capped).unwrap();
        FAKE_HELD.with(|held| held.set((1 << 20) - 1));
        let step = |held: fn() -> usize| {
            report(
                &do_endgame_step(
                    handle,
                    &endgame_step_request(r#"{"ms":60000}"#),
                    frozen,
                    held,
                )
                .unwrap(),
            )
        };
        let refused = step(fake_held);
        assert_eq!(refused["stopped"], "memory", "{refused}");
        assert_eq!(refused["moves"], serde_json::Value::Null, "{refused}");
        assert_eq!(refused["play"], serde_json::Value::Null, "{refused}");
        FAKE_HELD.with(|held| held.set(0));
        let mut roomy = step(fake_held);
        assert_ne!(roomy["stopped"], "memory", "{roomy}");
        roomy
            .as_object_mut()
            .unwrap()
            .insert("steps".into(), 1.into());
        assert_eq!(roomy, free_answer);
        do_endgame_free(handle).unwrap();
    }

    // draws_of stopped by the cap (1 MiB, less than a buffer kept holds) says
    // so in out_of_memory_in, the answer otherwise the step's own: its play,
    // value, win, moves, and candidates, none with draws. The one test whose
    // cap reads the allocator's own count, moved by a real allocation (other
    // tests' allocations only add to it)
    #[test]
    fn draws_of_stopped_by_the_cap_says_so_and_answers_as_a_step() {
        let handle = endgame_of(
            "tiny-end-oom-draws",
            &[S, B, D, F, G, H, I],
            &[E, S, B, D, F, G, H, I, J],
            r#","model":"random_draws","exchanges":[0,0]"#,
        )
        .unwrap();
        let step = endgame_step(handle, r#"{"ms":60000}"#);
        assert_ne!(step["stopped"], "memory", "{step}");
        let roomy = endgame_step(handle, r#"{"ms":0,"draws_of":0}"#);
        assert!(roomy["candidates"][0]["draws"].is_array(), "{roomy}");
        let kept = std::hint::black_box(vec![1u8; 2 << 20]);
        ENDGAMES
            .lock()
            .unwrap()
            .live
            .get_mut(&handle)
            .unwrap()
            .max_memory = Some(1 << 20);
        let mut stopped = endgame_step(handle, r#"{"ms":0,"draws_of":0}"#);
        drop(kept);
        assert_eq!(stopped["stopped"], "memory", "{stopped}");
        assert_eq!(stopped["out_of_memory_in"], "draws", "{stopped}");
        let fields = stopped.as_object_mut().unwrap();
        fields.insert("stopped".into(), step["stopped"].clone());
        fields.remove("out_of_memory_in");
        assert_eq!(stopped, step);
        for field in ["play", "value", "win", "moves", "candidates"] {
            assert!(step.get(field).is_some(), "{field}: {step}");
        }
        do_endgame_free(handle).unwrap();
    }

    // an endgame warmed by one on a board without a phoney played since
    // answers as a cold one does: CAT, a Q under its A, and an O put under its
    // C (OQ no word) leave COD to play down from C, a word no valid move could
    // make on the board before the O
    #[test]
    fn a_warm_endgame_after_a_phoney_answers_as_a_cold_one() {
        const D: u8 = 4;
        const O: u8 = 15;
        const Q: u8 = 17;
        let lexicon = "tiny-end-warm-phoney";
        do_this_on_startup().unwrap();
        let mut words = [&[C, A, T][..], &[C, O, D]]
            .iter()
            .map(|&word| word.into())
            .collect::<Vec<bites::Bites>>();
        words.sort_unstable();
        let bytes = build::build(
            build::BuildContent::Gaddawg,
            build::BuildLayout::Wolges,
            build::BuildOrder::Sorted,
            &words,
        )
        .unwrap();
        let graph = Kwg::from_reader::<kwg::Node22>(bytes.len(), |at, piece| {
            piece.copy_from_slice(&bytes[at..at + piece.len()])
        })
        .unwrap();
        CACHED_KWG
            .write()
            .unwrap()
            .insert(lexicon.into(), CachedKwg::new(graph).into());
        let board_with = |put: &[(usize, usize, u8)]| {
            let mut board =
                serde_json::from_str::<Vec<Vec<i8>>>(&late_board(&[D, O, E, Q])).unwrap();
            for &(row, col, tile) in put {
                board[row][col] = tile as i8;
            }
            serde_json::to_string(&board).unwrap()
        };
        let endgame_on = |board: &str, others: &[u8], more: &str| {
            let _ = others;
            do_endgame_new(
                &endgame_new_request(&format!(
                    r#"{{"rack":[{D}],"board":{board},"lexicon":"{lexicon}","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0{more}}}"#
                )),
                none_held, no_page,
            )
            .unwrap()
        };
        let before = board_with(&[(3, 7, Q)]);
        let after = board_with(&[(3, 7, Q), (3, 6, O)]);
        let source = endgame_on(&before, &[O, E], "");
        endgame_step(source, r#"{"ms":60000}"#);
        let cold = endgame_on(&after, &[E], "");
        let cold_answer = endgame_step(cold, r#"{"ms":60000}"#);
        let warm = endgame_on(&after, &[E], &format!(r#","warm_from":{source}"#));
        let warm_answer = endgame_step(warm, r#"{"ms":60000}"#);
        for field in ["play", "value", "spread"] {
            assert_eq!(
                warm_answer[field], cold_answer[field],
                "{field}: warm {warm_answer} cold {cold_answer}"
            );
        }
        for handle in [source, cold, warm] {
            do_endgame_free(handle).unwrap();
        }
    }

    // a what-if warmed by an endgame before it answers as a cold one does, on
    // fewer nodes, taking that one's table; refused from an endgame of another
    // lexicon, or from no such endgame
    #[test]
    fn a_warm_what_if_answers_as_a_cold_one() {
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let lexicon = "tiny-end-warm";
        let cold = endgame_of(lexicon, &rack, &others, "").unwrap();
        let cold_answer = endgame_step(cold, r#"{"ms":60000}"#);
        assert_eq!(cold_answer["exact"], true);
        let source = endgame_of(lexicon, &rack, &others, "").unwrap();
        assert_eq!(endgame_step(source, r#"{"ms":60000}"#), cold_answer);
        let warm = endgame_of(
            lexicon,
            &rack,
            &others,
            &format!(r#","warm_from":{source}"#),
        )
        .unwrap();
        let warm_answer = endgame_step(warm, r#"{"ms":60000}"#);
        assert_eq!(warm_answer["exact"], true);
        for field in ["play", "value", "spread", "line"] {
            assert_eq!(warm_answer[field], cold_answer[field], "{field}");
        }
        assert!(
            warm_answer["nodes"].as_u64().unwrap() < cold_answer["nodes"].as_u64().unwrap(),
            "{warm_answer} {cold_answer}"
        );
        // the source keeps its answer; its table left it
        assert_eq!(endgame_step(source, r#"{"ms":0}"#), cold_answer);

        // another lexicon
        let other = endgame_of("tiny-end-warm-other", &rack, &others, "").unwrap();
        let err =
            endgame_of(lexicon, &rack, &others, &format!(r#","warm_from":{other}"#)).unwrap_err();
        assert!(err.contains("another lexicon"), "{err}");
        // no such endgame
        do_endgame_free(cold).unwrap();
        let err =
            endgame_of(lexicon, &rack, &others, &format!(r#","warm_from":{cold}"#)).unwrap_err();
        assert!(err.contains("freed"), "{err}");
        for handle in [source, warm, other] {
            do_endgame_free(handle).unwrap();
        }
    }

    // the late board of the racks with these tiles put after its last, each
    // then on the board and unseen no more
    fn late_board_with(racks: &[u8], put: &[u8]) -> String {
        let mut board = serde_json::from_str::<Vec<Vec<i8>>>(&late_board(racks)).unwrap();
        let mut squares = (board[7..].iter_mut().flatten()).skip_while(|tile| **tile != 0);
        for &tile in put {
            *squares.next().unwrap() = tile as i8;
        }
        serde_json::to_string(&board).unwrap()
    }

    // an endgame on this board, player 0 to move, with what more is given
    fn endgame_on(lexicon: &str, rack: &[u8], board: &str, more: &str) -> u32 {
        tiny_lexicon(lexicon);
        do_endgame_new(
            &endgame_new_request(&format!(
                r#"{{"rack":{rack:?},"board":{board},"lexicon":"{lexicon}","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0{more}}}"#
            )),
            none_held, no_page,
        )
        .unwrap()
    }

    // an endgame warmed by another answers as a cold one does, whatever
    // either's bag holds, on a board holding every tile of that one's or not;
    // the source's table moves to it, and the source steps on cold. With tiles
    // in the bag every move is a search of many endgames sharing the one
    // table, this one's from the source
    #[test]
    fn a_warm_endgame_answers_as_a_cold_one_whatever_the_bag() {
        let rack = [S, B, D, F, G, H, I];
        let others = [E, S, B, D, F, G, H, I, J, G];
        let racks = [&rack[..], &others].concat();
        let model = r#","model":"random_draws","exchanges":[0,0]"#;
        let rack_of = |put: &[u8]| {
            let mut left = rack.to_vec();
            for tile in put {
                if let Some(at) = left.iter().position(|held| held == tile) {
                    left.remove(at);
                }
            }
            left
        };
        // each a rack, the tiles put on the board, and with them how many
        // tiles the bag holds
        let positions = [
            (rack.to_vec(), &[][..], 3),
            (rack.to_vec(), &[G][..], 2),
            (rack.to_vec(), &[G, J][..], 1),
            (rack_of(&[S, B]), &[G, J, E, S, B][..], 0),
            (rack_of(&[S, B, D]), &[G, J, E, S, B, H, D][..], 0),
        ];
        let lexicon = "tiny-end-warm-bag";
        let new = |(rack, put, bag): &(Vec<u8>, &[u8], usize), warm: Option<u32>| {
            let mut more = match bag {
                0 => String::new(),
                1 => r#","model":"random_draws""#.into(),
                _ => model.into(),
            };
            if let Some(from) = warm {
                more += &format!(r#","warm_from":{from}"#);
            }
            endgame_on(lexicon, rack, &late_board_with(&racks, put), &more)
        };
        let exact = |handle| {
            let answer = endgame_step(handle, r#"{"ms":60000}"#);
            assert_eq!(answer["exact"], true, "{answer}");
            answer
        };
        // every source with every target, later or earlier
        for source in &positions {
            for target in &positions {
                let cold = new(target, None);
                let cold_answer = exact(cold);
                let from = new(source, None);
                let from_answer = exact(from);
                let warm = new(target, Some(from));
                assert!(ENDGAMES.lock().unwrap().live[&from].table.is_none());
                let warm_answer = exact(warm);
                let of = format!("bag {} from bag {}", target.2, source.2);
                assert_eq!(warm_answer["bag"], target.2, "{of}");
                for field in ["play", "value", "spread", "win", "exact"] {
                    assert_eq!(warm_answer[field], cold_answer[field], "{of}: {field}");
                }
                // the source steps on cold, to its answer
                let again = endgame_step(from, r#"{"ms":60000}"#);
                for field in ["play", "value", "exact"] {
                    assert_eq!(again[field], from_answer[field], "{of}: {field}");
                }
                for handle in [cold, from, warm] {
                    do_endgame_free(handle).unwrap();
                }
            }
        }
    }

    // a game stepped forward and back: an endgame at a turn, the next turn's
    // warmed by it, and the first again warmed by that, each answering as a
    // cold one does, the first again on fewer nodes, with the bag empty and
    // with tiles in it
    #[test]
    fn a_warm_endgame_steps_forward_then_back() {
        let lexicon = "tiny-end-warm-back";
        let model = r#","model":"random_draws","exchanges":[0,0]"#;
        let rack = [S, E, A, T, C, A, T];
        let early = (
            rack.to_vec(),
            late_board(&[&rack[..], &[A, T, E, E]].concat()),
            "",
        );
        // the mover's AT on row 0, a word no tile of the late board touches
        let mut board = serde_json::from_str::<Vec<Vec<i8>>>(&early.1).unwrap();
        board[0][0..2].copy_from_slice(&[A as i8, T as i8]);
        let late = (
            vec![S, E, C, A, T],
            serde_json::to_string(&board).unwrap(),
            "",
        );
        // with two in the bag, then the mover's CATS, one drawn, and the other
        // side to move with one in the bag
        let bag_rack = [S, B, D, F, G, H, I];
        let bag_others = [E, S, B, D, F, G, H, I, J];
        let bag_board = late_board(&[&bag_rack[..], &bag_others].concat());
        let bag_early = (bag_rack.to_vec(), bag_board, model);
        let mut board = serde_json::from_str::<Vec<Vec<i8>>>(&bag_early.1).unwrap();
        board[2][9] = S as i8;
        let bag_late = (
            bag_others[..7].to_vec(),
            serde_json::to_string(&board).unwrap(),
            r#","model":"random_draws""#,
        );
        for (t0, t1) in [(early, late), (bag_early, bag_late)] {
            let answer = |(rack, board, more): &(Vec<u8>, String, &str), warm: Option<u32>| {
                let warm = warm.map_or(String::new(), |from| format!(r#","warm_from":{from}"#));
                let handle = endgame_on(lexicon, rack, board, &format!("{more}{warm}"));
                let answer = endgame_step(handle, r#"{"ms":60000}"#);
                assert_eq!(answer["exact"], true, "{answer}");
                (handle, answer)
            };
            let (cold0, cold0_answer) = answer(&t0, None);
            let (cold1, cold1_answer) = answer(&t1, None);
            let (first, _) = answer(&t0, None);
            let (next, next_answer) = answer(&t1, Some(first));
            let (back, back_answer) = answer(&t0, Some(next));
            for (warm, cold) in [(&next_answer, &cold1_answer), (&back_answer, &cold0_answer)] {
                for field in ["play", "value", "spread", "win", "exact"] {
                    assert_eq!(warm[field], cold[field], "{field}: {warm} {cold}");
                }
            }
            let (warm, cold) = (&back_answer["nodes"], &cold0_answer["nodes"]);
            assert!(warm.as_u64() < cold.as_u64(), "{warm} {cold}");
            for handle in [cold0, cold1, first, next, back] {
                do_endgame_free(handle).unwrap();
            }
        }
    }

    #[test]
    fn a_warm_endgame_takes_the_table_rather_than_a_copy_alone() {
        alone("tests::a_warm_endgame_takes_the_table_rather_than_a_copy");
    }

    // the table a source reserved (8 MiB, far more than an endgame's other
    // state) moves to the endgame it warms: the page holds no second one as
    // that one is made, nor as it steps, with the bag empty or not
    #[test]
    #[ignore = "run alone by a_warm_endgame_takes_the_table_rather_than_a_copy_alone"]
    fn a_warm_endgame_takes_the_table_rather_than_a_copy() {
        let lexicon = "tiny-end-warm-held";
        for (rack, others, model) in [
            (
                &[S, B, D, F, G, H, I][..],
                &[E, S, B, D, F, G, H, I, J][..],
                r#","model":"random_draws","exchanges":[0,0]"#,
            ),
            (&[S, E, A, T][..], &[A, T, E][..], ""),
        ] {
            let more = format!(r#"{model},"reserve_mb":8"#);
            let from = endgame_of(lexicon, rack, others, &more).unwrap();
            let before = held_bytes();
            endgame_step(from, r#"{"ms":60000}"#);
            let source = held_bytes();
            assert!(source - before >= 8 << 20, "{model}: {before} {source}");
            let more = format!(r#"{model},"warm_from":{from}"#);
            let warm = endgame_of(lexicon, rack, others, &more).unwrap();
            let made = held_bytes();
            assert!(made < source + (1 << 20), "{model}: {source} {made}");
            let answer = endgame_step(warm, r#"{"ms":60000}"#);
            assert_eq!(answer["exact"], true, "{answer}");
            let stepped = held_bytes();
            assert!(stepped < source + (1 << 20), "{model}: {source} {stepped}");
            for handle in [from, warm] {
                do_endgame_free(handle).unwrap();
            }
        }
    }

    // what endgame_new and endgame_step refuse, each before it solves
    #[test]
    fn an_endgame_refuses_what_it_cannot_solve() {
        let full = [S, E, A, T, C, A, T];
        for (rack, others, more, wanted) in [
            (
                &full[..],
                &[A, T, E, S, E, A, T, E, E][..],
                r#","exchanges":[0,0]"#,
                "model: \"info_sets\", \"determinized\", \"random_draws\", \"adversarial\", or \"cooperative\" with 2 tiles in the bag, found none",
            ),
            (
                &full[..],
                &[A, T, E, S, E, A, T, E, E][..],
                r#","model":"blind","exchanges":[0,0]"#,
                "model: \"info_sets\", \"determinized\", \"random_draws\", \"adversarial\", or \"cooperative\" with 2 tiles in the bag, found \"blind\"",
            ),
            (
                &full[..],
                &[A, T, E, S, E, A, T, E, E][..],
                r#","model":"info_sets""#,
                "exchanges: each player's, with 2 tiles in the bag",
            ),
            (
                &full[..],
                &[A, T, E, S, E, A, T, E, E][..],
                r#","model":"info_sets","exchanges":[0,-1]"#,
                "exchanges: each must be >= 0, found [0, -1]",
            ),
            (
                &[S, E, A, T][..],
                &[A, T, E, S, E, A, T, E][..],
                "",
                "endgame: with a tile in the bag the rack must be full",
            ),
            (
                &[S, E][..],
                &[][..],
                "",
                "endgame: the other side holds no tiles, so the game is over",
            ),
        ] {
            let err = endgame_of("tiny-end-refuse", rack, others, more).unwrap_err();
            assert_eq!(err, wanted);
        }
        let none = endgame_of("tiny-end-refuse", &[S], &[A, T], r#","max_memory_mb":0"#).unwrap();
        let answer = report(
            &do_endgame_step(
                none,
                &endgame_step_request(r#"{"ms":60000}"#),
                frozen,
                held_bytes,
            )
            .unwrap(),
        );
        assert_eq!(answer["stopped"], "memory", "{answer}");
        do_endgame_free(none).unwrap();
        tiny_lexicon("tiny-end-refuse");
        let board = late_board(&[A, T, E]);
        let err = do_endgame_new(
            &endgame_new_request(&format!(
                r#"{{"rack":[],"board":{board},"lexicon":"tiny-end-refuse","rules":"CrosswordGame","scores":[0,0],"turn":0,"zero_turns":0,"pass_turns":0}}"#
            )),
            held_bytes, no_page,
        )
        .unwrap_err();
        assert_eq!(err, "endgame: the rack is empty");
        let handle = endgame_of("tiny-end-refuse", &[S], &[A, T], "").unwrap();
        let untimed = endgame_step(handle, "{}");
        assert_eq!(untimed["exact"], true);
        assert_eq!(
            do_endgame_step(
                handle,
                &endgame_step_request(r#"{"ms":-1}"#),
                frozen,
                held_bytes
            )
            .unwrap_err(),
            "ms: -1 is not a time to run"
        );
        do_endgame_free(handle).unwrap();
    }

    // more english tiles, none of them in a tiny lexicon's words
    const B: u8 = 2;
    const D: u8 = 4;
    const F: u8 = 6;
    const G: u8 = 7;
    const H: u8 = 8;
    const I: u8 = 9;
    const J: u8 = 10;

    // a board as json for threats: CAT across row 11 from column 6. Every
    // other tile not unseen and not on the watcher's rack lies in a block from
    // the top left row by row. Its first row and first column hold tiles no
    // word has. So no play touches it.
    fn threats_board(unseen: &[u8], rack: &[u8]) -> String {
        do_this_on_startup().unwrap();
        let rules = CACHED_GAME_CONFIG.read().unwrap();
        let alphabet = rules["CrosswordGame"].alphabet();
        let mut left = (0..alphabet.len())
            .map(|tile| alphabet.freq(tile))
            .collect::<Vec<_>>();
        for &tile in unseen.iter().chain(rack).chain(&[C, A, T]) {
            left[tile as usize] -= 1;
        }
        assert_eq!(left[0], 0, "a blank goes unseen or on the rack");
        let (mut junk, mut others) = (Vec::new(), Vec::new());
        for tile in 1..alphabet.len() {
            for _ in 0..left[tile as usize] {
                if [A, C, E, S, T].contains(&tile) {
                    others.push(tile);
                } else {
                    junk.push(tile);
                }
            }
        }
        let mut board = vec![vec![0i8; 15]; 15];
        let block = junk.len() + others.len();
        assert!(block / 15 < 10, "the block stays clear of CAT");
        for at in 0..block {
            let (row, col) = (at / 15, at % 15);
            board[row][col] = if row == 0 || col == 0 {
                junk.pop()
            } else {
                others.pop().or_else(|| junk.pop())
            }
            .unwrap() as i8;
        }
        board[11][6] = C as i8;
        board[11][7] = A as i8;
        board[11][8] = T as i8;
        serde_json::to_string(&board).unwrap()
    }

    // a threats answer to a request on threats_board, parsed
    fn threats_of(unseen: &[u8], rack: &[u8], more: &str) -> serde_json::Value {
        tiny_lexicon("tiny-threats");
        let req = threats_request(&format!(
            r#"{{"rack":{},"board":{},"lexicon":"tiny-threats","rules":"CrosswordGame"{more}}}"#,
            serde_json::to_string(rack).unwrap(),
            threats_board(unseen, rack),
        ));
        serde_json::from_str(&do_threats(&req, || 0.0).unwrap()).unwrap()
    }

    fn assert_near(found: &serde_json::Value, want: f64) {
        let found = found.as_f64().unwrap();
        assert!((found - want).abs() < 1e-12, "{found} is not {want}");
    }

    // each square some play places a tile on, as (row, col, square), row by
    // row; every square a tile is on is null, every other one not
    fn threat_squares(answer: &serde_json::Value) -> Vec<(i64, i64, serde_json::Value)> {
        let rows = answer["squares"].as_array().unwrap();
        assert_eq!(rows.len(), 15);
        let mut reached = Vec::new();
        for (row, squares) in (0..).zip(rows) {
            let squares = squares.as_array().unwrap();
            assert_eq!(squares.len(), 15);
            for (col, square) in (0..).zip(squares) {
                if square.is_null() {
                    continue;
                }
                if square["best"] == 0 {
                    assert_eq!(square["chance"], 0.0);
                    assert_eq!(square["expected"], 0.0);
                    assert_eq!(square["reach"], 0.0);
                } else {
                    // a rack holding the best play there holds a play there
                    let (chance, reach) = (square["chance"].as_f64(), square["reach"].as_f64());
                    assert!(reach.unwrap() >= chance.unwrap() - 1e-12, "{square}");
                    reached.push((row, col, square.clone()));
                }
            }
        }
        reached
    }

    // each play, as (down, lane, idx, word, tiles)
    fn threat_plays(answer: &serde_json::Value) -> Vec<serde_json::Value> {
        (answer["plays"].as_array().unwrap().iter())
            .map(|play| {
                serde_json::json!([
                    play["down"],
                    play["lane"],
                    play["idx"],
                    play["word"],
                    play["tiles"]
                ])
            })
            .collect()
    }

    // unseen: two S and seven tiles no word has. A rack of 7 of them is one of
    // C(9, 7) = 36 ways. There are 29 racks: 1 with no S, 7 with one S, and 21
    // with two. Only the one with no S (all seven others) holds no play: each
    // play places one S (cats, scat, as down). So each play, each square some
    // play places a tile on, and the best play are held 35 times in 36.
    #[test]
    fn threats_deal_the_opponent_a_rack_from_the_tiles_unseen() {
        let unseen = [S, S, B, D, F, G, H, I, J];
        let rack = [0, 0, I, I, I, I, I];
        let all = threats_of(&unseen, &rack, "");
        assert_eq!(all["racks"], 29);
        assert_eq!(all["count"], 3);
        let mut plays = threat_plays(&all);
        plays.sort_by_key(|play| play.to_string());
        let mut want = vec![
            serde_json::json!([false, 11, 6, [0, 0, 0, S], [S]]),
            serde_json::json!([false, 11, 5, [S, 0, 0, 0], [S]]),
            serde_json::json!([true, 7, 11, [0, S], [S]]),
        ];
        want.sort_by_key(|play| play.to_string());
        assert_eq!(plays, want);
        let listed = all["plays"].as_array().unwrap();
        for play in listed {
            assert_near(&play["chance"], 35.0 / 36.0);
        }
        let top = listed[0]["score"].as_i64().unwrap();
        assert!(
            listed
                .iter()
                .all(|play| play["score"].as_i64().unwrap() <= top)
        );
        assert_near(&all["expected_best"], 35.0 / 36.0 * top as f64);
        assert_eq!(all["bingo"], 0.0);
        assert_eq!(all["exact"], true);
        assert_eq!(all["covered"], 1.0);
        assert_eq!(all["samples"], 0);
        assert!(all["squares"][11][6].is_null());
        let squares = threat_squares(&all);
        assert_eq!(squares.len(), 3);
        for (row, col, square) in &squares {
            assert_near(&square["chance"], 35.0 / 36.0);
            let best = square["best"].as_f64().unwrap();
            assert_near(&square["expected"], 35.0 / 36.0 * best);
            assert_near(&square["reach"], 35.0 / 36.0);
            let (row, col) = (Some(*row), Some(*col));
            let placing = listed.iter().find(|play| {
                let (lane, idx) = (play["lane"].as_i64(), play["idx"].as_i64());
                let word = play["word"].as_array().unwrap();
                let at = word.iter().position(|tile| tile != 0).unwrap() as i64;
                if play["down"] == true {
                    (lane, idx.map(|idx| idx + at)) == (col, row)
                } else {
                    (lane, idx.map(|idx| idx + at)) == (row, col)
                }
            });
            assert_eq!(square["best"], placing.unwrap()["score"]);
        }
        // the best two of them, the best first
        let two = threats_of(&unseen, &rack, r#","count":2"#);
        assert_eq!(two["count"], 3);
        assert_eq!(two["plays"].as_array().unwrap()[..], listed[..2]);
    }

    // the opponent kept an S or a B, alike. With the S it holds every play.
    // With the B its other six are 6 of the 8 left (two S among them): none is
    // an S once in C(8, 6) = 28 ways. So each play is held 1/2 + 1/2 * 27/28 =
    // 55/56 of the time. There are 29 racks: 28 with the S kept, and the one
    // with the B but no S.
    #[test]
    fn threats_weigh_the_leaves_the_opponent_may_have_kept() {
        let kept =
            format!(r#","kept":[{{"tiles":[{S}],"weight":1}},{{"tiles":[{B}],"weight":1}}]"#);
        let answer = threats_of(&[S, S, B, D, F, G, H, I, J], &[0, 0, I, I, I, I, I], &kept);
        assert_eq!(answer["racks"], 29);
        for play in answer["plays"].as_array().unwrap() {
            assert_near(&play["chance"], 55.0 / 56.0);
        }
        for (_, _, square) in threat_squares(&answer) {
            assert_near(&square["chance"], 55.0 / 56.0);
        }
        // the same leaves as leaves
        let rack = [0, 0, I, I, I, I, I];
        let mut request = report(&threats_request(&format!(
            r#"{{"rack":{},"board":{},"lexicon":"tiny-threats","rules":"CrosswordGame"{kept}}}"#,
            serde_json::to_string(&rack).unwrap(),
            threats_board(&[S, S, B, D, F, G, H, I, J], &rack),
        )));
        let held = request.as_object_mut().unwrap().remove("kept").unwrap();
        request["leaves"] = held;
        let again = report(&do_threats(&request.to_string(), || 0.0).unwrap());
        assert_eq!(again, answer);
    }

    // fewer tiles unseen than a rack holds: the opponent holds them all, so
    // every play of them is certain, a blank's as any letter as well as the S
    // as itself (cats with the S, or with the blank as an S)
    #[test]
    fn threats_give_the_opponent_every_tile_unseen_when_too_few_are_left() {
        let answer = threats_of(&[0, S, B], &[0, I, I, I, I, I, I], "");
        assert_eq!(answer["racks"], 1);
        let listed = answer["plays"].as_array().unwrap();
        assert_eq!(answer["count"], listed.len());
        for play in listed {
            assert_eq!(play["chance"], 1.0);
        }
        for (_, _, square) in threat_squares(&answer) {
            assert_eq!(square["chance"], 1.0);
            assert_eq!(square["expected"], square["best"].as_f64().unwrap());
        }
        assert_eq!(
            answer["expected_best"],
            listed[0]["score"].as_f64().unwrap()
        );
        assert!(answer["bingo"].is_null(), "three tiles, not a rack's");
        let plays = threat_plays(&answer);
        let blank_s = -(S as i8);
        for want in [
            serde_json::json!([false, 11, 6, [0, 0, 0, S], [S]]),
            serde_json::json!([false, 11, 6, [0, 0, 0, blank_s], [0]]),
        ] {
            assert!(plays.contains(&want), "{want}");
        }
    }

    // the tiles unseen as counts, the rack then empty: the same answer as the
    // rack gives. Not both.
    #[test]
    fn threats_take_the_tiles_unseen_as_counts() {
        let unseen = [S, S, B, D, F, G, H, I, J];
        let rack = [0, 0, I, I, I, I, I];
        let want = threats_of(&unseen, &rack, "");
        let mut counts = vec![0u8; 27];
        for tile in unseen {
            counts[tile as usize] += 1;
        }
        let board = threats_board(&unseen, &rack);
        let req = |rack: &str| {
            threats_request(&format!(
                r#"{{"rack":{rack},"board":{board},"lexicon":"tiny-threats","rules":"CrosswordGame","unseen":{}}}"#,
                serde_json::to_string(&counts).unwrap(),
            ))
        };
        let found = do_threats(&req("[]"), || 0.0).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&found).unwrap(),
            want
        );
        assert_eq!(
            do_threats(&req("[9]"), || 0.0).unwrap_err(),
            "rack, unseen: give one or the other"
        );
    }

    // ms run out (a clock moving a whole ms each read, read after each rack):
    // the half of 34 ms left after the listing is gone once 16 racks are
    // counted, the likeliest first: the 7 with one S (2 ways in 36 each), then
    // of those dealt 1 way,
    // in tile order, the one with no S and 8 with two. They hold 23/36 of the
    // chance and the plays 22/36 of it. Then 16 racks are drawn from the 13
    // left, each with two S, so each play's chance is estimated at 22/36 plus
    // the 13/36 left: 35/36, as an unbiased estimate must be here. The same
    // seed draws the same racks.
    #[test]
    fn threats_count_the_likeliest_racks_then_draw_from_the_rest() {
        let unseen = [S, S, B, D, F, G, H, I, J];
        let rack = [0, 0, I, I, I, I, I];
        tiny_lexicon("tiny-threats");
        let req = threats_request(&format!(
            r#"{{"rack":{},"board":{},"lexicon":"tiny-threats","rules":"CrosswordGame","ms":34,"seed":7}}"#,
            serde_json::to_string(&rack).unwrap(),
            threats_board(&unseen, &rack),
        ));
        let ask = || {
            let clock = std::cell::Cell::new(0.0);
            let now = || {
                let time = clock.get();
                clock.set(time + 1.0);
                time
            };
            let answer = do_threats(&req, now).unwrap();
            assert_eq!(
                clock.get(),
                35.0,
                "read when asked, listing, listed, then after each rack counted and drawn"
            );
            serde_json::from_str::<serde_json::Value>(&answer).unwrap()
        };
        let answer = ask();
        assert_eq!(answer["exact"], false);
        assert_eq!(answer["list_ms"], 1.0);
        assert_near(&answer["covered"], 23.0 / 36.0);
        assert_eq!(answer["samples"], 16);
        assert_eq!(answer["racks"], 29);
        for play in answer["plays"].as_array().unwrap() {
            assert_near(&play["chance"], 35.0 / 36.0);
        }
        for (_, _, square) in threat_squares(&answer) {
            assert_near(&square["chance"], 35.0 / 36.0);
        }
        assert_eq!(ask(), answer);
    }

    // an inference holding no leaves (infer's answer once the bag is empty)
    // deals the opponent the whole rack, as no kept leaves do
    #[test]
    fn threats_given_an_inference_holding_no_leaves_deal_the_whole_rack() {
        let _one = one_infer_test();
        tiny_lexicon("tiny-infer-late");
        let (rack, others) = ([S, E, A, T], [A, T, E]);
        let racks = rack.iter().chain(&others).copied().collect::<Vec<_>>();
        let inference = report(
            &do_infer(&infer_request(&format!(
                r#"{{"rack":{rack:?},"board":{},"lexicon":"tiny-infer-late","leave":"noleave","rules":"CrosswordGame","play":{PASS},"fuzz":{},"list":{}}}"#,
                late_board(&racks),
                infer::FUZZ,
                u32::MAX
            )))
            .unwrap(),
        );
        assert_eq!(inference["count"], 0);
        let handle = inference["handle"].as_u64().unwrap() as u32;
        let (unseen, rack) = ([S, S, B, D, F, G, H, I, J], [0, 0, I, I, I, I, I]);
        let answer = threats_of(&unseen, &rack, &format!(r#","inferred":{handle}"#));
        assert_eq!(answer["racks"], 29);
        assert_eq!(answer, threats_of(&unseen, &rack, ""));
        do_infer_free(handle).unwrap();
    }

    // the opponent known to hold an S: every rack holds one, so every play is
    // certain
    #[test]
    fn threats_deal_around_the_tiles_the_opponent_is_known_to_hold() {
        let unseen = [S, S, B, D, F, G, H, I, J];
        let rack = [0, 0, I, I, I, I, I];
        let answer = threats_of(&unseen, &rack, &format!(r#","known":[{S}]"#));
        assert_eq!(answer["racks"], 28);
        for play in answer["plays"].as_array().unwrap() {
            assert_near(&play["chance"], 1.0);
        }
    }

    // threats a step at a time: a step of 32 ms (each read moving the clock 1
    // ms on, read after each rack) counts 16 racks, the likeliest, and draws
    // 16 from the rest, as threats with ms does; a step with no ms
    // counts the rest, the answer then exact and as threats gives it. Freed
    // once only, and no step after.
    #[test]
    fn threats_step_count_every_rack_in_the_end() {
        let unseen = [S, S, B, D, F, G, H, I, J];
        let rack = [0, 0, I, I, I, I, I];
        tiny_lexicon("tiny-threats");
        let req = threats_request(&format!(
            r#"{{"rack":{},"board":{},"lexicon":"tiny-threats","rules":"CrosswordGame","seed":7}}"#,
            serde_json::to_string(&rack).unwrap(),
            threats_board(&unseen, &rack),
        ));
        let clock = std::cell::Cell::new(0.0);
        let now = || {
            let time = clock.get();
            clock.set(time + 1.0);
            time
        };
        let handle = do_threats_new(&req).unwrap();
        let step = |ms: &str| {
            let answer =
                do_threats_step(handle, &threats_step_request(&format!(r#"{{{ms}}}"#)), now)
                    .unwrap();
            serde_json::from_str::<serde_json::Value>(&answer).unwrap()
        };
        while step(r#""ms":1"#)["walked"] != 1.0 {}
        let first = step(r#""ms":32"#);
        assert_eq!(first["exact"], false);
        assert_near(&first["covered"], 23.0 / 36.0);
        assert_eq!(first["samples"], 16);
        for play in first["plays"].as_array().unwrap() {
            assert_near(&play["chance"], 35.0 / 36.0);
        }
        let mut last = step("");
        assert_eq!(last["exact"], true);
        assert_eq!(last["covered"], 1.0);
        assert_eq!(last["samples"], 0);
        let mut all = threats_of(&unseen, &rack, "");
        for answer in [&mut last, &mut all] {
            answer.as_object_mut().unwrap().remove("list_ms");
            for play in answer["plays"].as_array_mut().unwrap() {
                let chance = play["chance"].as_f64().unwrap();
                play["chance"] = serde_json::json!((chance * 1e9).round());
            }
        }
        assert_eq!(last, all);
        assert_eq!(do_threats_free(handle), Ok(()));
        let gone = format!("threats {handle}: none such, or freed");
        assert_eq!(do_threats_free(handle), Err(gone.clone()));
        assert_eq!(
            do_threats_step(handle, &threats_step_request("{}"), now),
            Err(gone)
        );
    }

    // a step of no time weighs nothing: before any weighing every chance is 0.
    // Once every rack is weighed, a step of no time lists the plays through a
    // square (S on (11, 9) is cats's alone), as many as asked; a square off
    // the board is refused
    #[test]
    fn threats_step_list_the_plays_through_a_square() {
        let unseen = [S, S, B, D, F, G, H, I, J];
        let rack = [0, 0, I, I, I, I, I];
        tiny_lexicon("tiny-threats");
        let req = threats_request(&format!(
            r#"{{"rack":{},"board":{},"lexicon":"tiny-threats","rules":"CrosswordGame"}}"#,
            serde_json::to_string(&rack).unwrap(),
            threats_board(&unseen, &rack),
        ));
        let handle = do_threats_new(&req).unwrap();
        let step = |more: &str| {
            let answer = do_threats_step(
                handle,
                &threats_step_request(&format!("{{{more}}}")),
                || 0.0,
            )
            .unwrap();
            serde_json::from_str::<serde_json::Value>(&answer).unwrap()
        };
        let none = step(r#""ms":0"#);
        assert_eq!(none["exact"], false);
        assert_eq!(none["covered"], 0.0);
        assert_eq!(none["samples"], 0);
        let all = step("");
        assert_eq!(all["exact"], true);
        let plays = all["plays"].as_array().unwrap();
        assert_eq!(plays.len(), 3);
        let through = step(r#""ms":0,"square":[11,9]"#);
        assert_eq!(through["exact"], true);
        assert_eq!(through["squares"], all["squares"]);
        let listed = through["plays"].as_array().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["word"], serde_json::json!([0, 0, 0, S]));
        let two = step(r#""ms":0,"count":2"#);
        assert_eq!(two["plays"].as_array().unwrap()[..], plays[..2]);
        assert!(
            step(r#""ms":0,"square":[0,0]"#)["plays"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            do_threats_step(
                handle,
                &threats_step_request(r#"{"ms":0,"square":[15,0]}"#),
                || 0.0
            )
            .unwrap_err(),
            "square: [15, 0] is off the board"
        );
        do_threats_free(handle).unwrap();
    }

    // f run with this thread's room set so that its growth past bytes is
    // refused; every other thread allocates as before
    fn refusing_from<T>(bytes: usize, f: impl FnOnce() -> T) -> T {
        let room = ROOM.replace(bytes.min(usize::MAX - 1));
        let answer = f();
        ROOM.set(room);
        answer
    }

    // the ignored test name run alone, in a process of its own, for a test
    // that reads the count of bytes held, which every other test's
    // allocations move
    fn alone(name: &str) {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--ignored", "--test-threads", "1"])
            .status()
            .unwrap();
        assert!(status.success(), "{name}");
    }

    fn many_lexicon(name: &str, jumbled: bool) {
        do_this_on_startup().unwrap();
        let letters = [A, C, E, S, T];
        let mut words = vec![Vec::new()];
        let mut from = 0;
        for _ in 0..4 {
            let to = words.len();
            for i in from..to {
                for &letter in &letters {
                    let mut word = words[i].clone();
                    word.push(letter);
                    words.push(word);
                }
            }
            from = to;
        }
        let mut words = (words.into_iter())
            .filter(|word| word.len() >= 2)
            .map(|word| word[..].into())
            .collect::<Vec<bites::Bites>>();
        words.sort_unstable();
        let bytes = if jumbled {
            build::build(
                build::BuildContent::DawgOnly,
                build::BuildLayout::Wolges,
                build::BuildOrder::Sorted,
                &build::make_alphagrams(&words).unwrap(),
            )
        } else {
            build::build(
                build::BuildContent::Gaddawg,
                build::BuildLayout::Wolges,
                build::BuildOrder::Sorted,
                &words,
            )
        }
        .unwrap();
        let graph = Kwg::from_reader::<kwg::Node22>(bytes.len(), |at, piece| {
            piece.copy_from_slice(&bytes[at..at + piece.len()])
        })
        .unwrap();
        CACHED_KWG
            .write()
            .unwrap()
            .insert(name.into(), CachedKwg::new(graph).into());
    }

    fn many_threats() -> String {
        many_lexicon("alloc-threats", false);
        let mut unseen = [0u8; 27];
        for tile in [A, C, E, S, T] {
            unseen[tile as usize] = 3;
        }
        threats_request(&format!(
            r#"{{"rack":[],"board":{},"lexicon":"alloc-threats","rules":"CrosswordGame","unseen":{}}}"#,
            cat_board(),
            serde_json::to_string(&unseen).unwrap(),
        ))
    }

    #[test]
    fn a_refused_threats_handle_does_not_use_a_number() {
        let req = many_threats();
        let make = || threats_made(serde_json::from_str(&req).unwrap()).unwrap();
        let mut made = ThreatsMade::default();
        let threats = make();
        // the bytes the handles' first growth takes
        let growth = refusing_from(usize::MAX - 1, || {
            let mut handles = ThreatsMade::default();
            let room = handles.live.try_reserve(1).map(|()| ROOM.get());
            usize::MAX - 1 - room.unwrap()
        });
        // that growth refused, while the question let go inside the refusal
        // takes what it takes (the first lock of a rules another test made)
        let refused = refusing_from(growth - 1, || made.insert(threats));
        assert_eq!(refused.err().as_deref(), Some(OUT_OF_MEMORY));
        assert!(made.live.is_empty());
        assert_eq!(made.insert(make()).unwrap(), 1);
    }

    #[test]
    fn a_threats_question_refused_its_scratch_answers_out_of_memory() {
        tiny_lexicon("alloc-threats-setup");
        let kwg = CACHED_KWG.read().unwrap()["alloc-threats-setup"].clone();
        let rules: std::sync::Arc<_> = CachedRules::new(game_config::make_english_game_config())
            .unwrap()
            .into();
        let mut unseen = [0u8; 27];
        unseen[A as usize] = 1;
        let req = threats_request(&format!(
            r#"{{"board":{},"lexicon":"alloc-threats-setup","rules":"CrosswordGame","unseen":{},"seed":1}}"#,
            cat_board(),
            serde_json::to_string(&unseen).unwrap(),
        ));
        let mut room = ThreatsRoom {
            move_generator: Some(rules.own_generator().unwrap()),
            ..ThreatsRoom::default()
        };
        let mut kibitzer = kibitzer::Kibitzer {
            available_tally: Vec::with_capacity(unseen.len()),
            board_tiles: Vec::with_capacity(15 * 15),
        };
        let mut make =
            |req| threats_in_room(req, kwg.clone(), rules.clone(), &mut kibitzer, &mut room);
        let small = serde_json::from_str(&req).unwrap();
        // enough to deal one tile, but not for the per-square score scratch
        let refused = refusing_from(768, || make(small));
        assert_eq!(refused.err().as_deref(), Some(OUT_OF_MEMORY));
        let mut retried = make(serde_json::from_str(&req).unwrap()).unwrap();
        assert_eq!(retried.make_racks(None, &|| 0.0), Ok(true));
        assert_eq!(retried.racks.as_slice(), &[(0, 1.0)]);
        assert_eq!(retried.pool, [A]);
    }

    // run alone though only its own thread is refused: its walk generates on a
    // generator its rules lend, made or grown by whichever test last held it,
    // and given back into their shared list, so what it allocates inside the
    // refusal depends on the tests beside it
    #[test]
    fn a_threats_walk_refused_its_growth_answers_out_of_memory_alone() {
        alone("tests::a_threats_walk_refused_its_growth_answers_out_of_memory");
    }

    #[test]
    #[ignore = "run alone by a_threats_walk_refused_its_growth_answers_out_of_memory_alone"]
    fn a_threats_walk_refused_its_growth_answers_out_of_memory() {
        let req = many_threats();
        let step = |handle: u32, more: &str| {
            let answer = do_threats_step(
                handle,
                &threats_step_request(&format!("{{{more}}}")),
                || 0.0,
            )
            .unwrap();
            serde_json::from_str::<serde_json::Value>(&answer).unwrap()
        };
        // a refused step's answer is read once the count is back
        let raw = |handle: u32, request: &str| do_threats_step(handle, request, || 0.0).unwrap();
        let (one, all) = (
            threats_step_request(r#"{"count":1}"#),
            threats_step_request("{}"),
        );
        let read = |answer: String| serde_json::from_str::<serde_json::Value>(&answer).unwrap();
        let whole = do_threats_new(&req).unwrap();
        let walked = step(whole, r#""count":1"#);
        assert_eq!(walked["exact"], true);
        assert!(walked.get("out_of_memory").is_none());
        assert!(walked["count"].as_u64().unwrap() > 1);
        // refused from 1 GiB, then from half as much again till the walk is
        let mut from = 1 << 30;
        let (short, refused) = loop {
            let short = do_threats_new(&req).unwrap();
            let refused = read(refusing_from(from, || raw(short, &one)));
            if refused["out_of_memory"] == true {
                break (short, refused);
            }
            do_threats_free(short).unwrap();
            from /= 2;
            assert!(from > 0, "{refused}");
        };
        assert_eq!(refused["exact"], false);
        let again = step(short, "");
        assert_eq!(again["out_of_memory"], true);
        assert_eq!(again["walked"], refused["walked"]);
        do_threats_free(short).unwrap();
        let listed = step(whole, "");
        let count = listed["count"].as_u64().unwrap();
        assert_eq!(listed["plays"].as_array().unwrap().len() as u64, count);
        let bytes = listed.to_string().len() / 2;
        let refused = read(refusing_from(bytes, || raw(whole, &all)));
        assert_eq!(refused["out_of_memory"], true);
        assert!(refused["plays"].as_array().unwrap().is_empty());
        assert_eq!(refused["squares"], listed["squares"]);
        assert_eq!(step(whole, ""), listed);
        do_threats_free(whole).unwrap();
    }

    #[test]
    fn a_threats_count_is_more_than_32_bits() {
        let rules = CachedRules::new(game_config::make_english_game_config()).unwrap();
        let found = ThreatsAnswer {
            racks: 0,
            count: u64::from(u32::MAX) + 1,
            expected_best: 0.0,
            bingo: None,
            covered: 0.0,
            samples: 0,
            list_ms: 0.0,
            exact: false,
            walked: 0.0,
            plays: ThreatPlays {
                kept: &[],
                held: &[],
                order: &[],
                through: None,
                cols: 15,
                most: 0,
                keys: &Interned::default(),
                holds: Default::default(),
            },
            squares: ThreatSquares {
                board_tiles: &[],
                cols: 15,
                square_best: &[],
                chance: Default::default(),
                expected: Default::default(),
                reach: Default::default(),
            },
            out_of_memory: false,
        };
        let answer = serde_json::from_str::<serde_json::Value>(
            &try_json_kept(&rules, &found).unwrap().unwrap(),
        )
        .unwrap();
        assert_eq!(answer["count"], u64::from(u32::MAX) + 1);
    }

    #[test]
    fn a_sim_refused_its_iterations_growth_answers_out_of_memory() {
        let sim = cat_sim("tiny-sim-oom");
        let step = |iterations: usize| {
            let answer = do_sim_step(
                sim,
                &sim_step_request(&format!(r#"{{"iterations":{iterations},"prune":false}}"#)),
                || 0.0,
                no_time,
            );
            serde_json::from_str::<serde_json::Value>(&answer.unwrap()).unwrap()
        };
        let held = || {
            let sims = SIMS.lock().unwrap();
            let c = &sims.live[&sim].candidates[0];
            (c.wins.len(), c.wins.capacity())
        };
        loop {
            step(1);
            let (len, capacity) = held();
            if len == capacity && capacity * std::mem::size_of::<f64>() >= 1 << 14 {
                break;
            }
        }
        let (len, capacity) = held();
        let before = step(0);
        let one = sim_step_request(r#"{"iterations":1,"prune":false}"#);
        // read once the count is back
        let refused = refusing_from((capacity + 1) * std::mem::size_of::<f64>(), || {
            do_sim_step(sim, &one, || 0.0, no_time)
        });
        let refused = serde_json::from_str::<serde_json::Value>(&refused.unwrap()).unwrap();
        assert_eq!(refused["out_of_memory"], true);
        assert_eq!(refused["stepped"], 0);
        assert_eq!(refused["iterations"], before["iterations"]);
        assert_eq!(held(), (len, capacity));
        let after = step(1);
        assert_eq!(after["out_of_memory"], true);
        assert_eq!(after["stepped"], 0);
        assert!(before.get("out_of_memory").is_none());
        do_sim_free(sim).unwrap();
    }

    #[test]
    fn an_analyze_refused_its_growth_answers_out_of_memory() {
        for (lexicon, rules, jumbled) in [
            ("alloc-analyze", "CrosswordGame", false),
            ("alloc-analyze-jumbled", "WordSmog", true),
        ] {
            many_lexicon(lexicon, jumbled);
            let ask = || {
                let req = serde_json::from_str::<AnalyzeRequest>(&format!(
                    r#"{{"rack":[{A},{C},{E},{S},{T},0,0],"board":{},"count":{},"lexicon":"{lexicon}","leave":"noleave","rules":"{rules}","exchanges":0,"pass_as_candidate":false}}"#,
                    cat_board(),
                    usize::MAX,
                ))
                .unwrap();
                let kwg = CACHED_KWG.read().unwrap()[lexicon].clone();
                do_analyze(req, &kwg)
            };
            let plays = serde_json::from_str::<serde_json::Value>(&ask().unwrap()).unwrap();
            assert!(plays.as_array().unwrap().len() > 1, "{rules}");
            let mut from = 1 << 30;
            let refused = loop {
                match refusing_from(from, ask) {
                    Ok(_) => from /= 2,
                    refused => break refused,
                }
                assert!(from > 0, "{rules}");
            };
            assert_eq!(refused, Err(OUT_OF_MEMORY.to_string()), "{rules}");
        }
    }

    #[test]
    fn an_endgame_reserving_more_than_the_page_holds_still_answers() {
        for mb in [usize::MAX, isize::MAX as usize >> 20] {
            let handle = endgame_of(
                "tiny-end-reserve",
                &[S, E, A, T],
                &[A, T, E],
                &format!(r#","reserve_mb":{mb}"#),
            )
            .unwrap();
            let answer = endgame_step(handle, r#"{"ms":60000}"#);
            assert_eq!(answer["exact"], true, "{mb}");
            do_endgame_free(handle).unwrap();
        }
    }

    // a json value's keys, sorted
    fn keys_of(value: &serde_json::Value) -> Vec<String> {
        let mut keys = value
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort_unstable();
        keys
    }

    // the stable exports' answers keep their keys, on one fixed position
    #[test]
    fn the_stable_exports_keep_their_json_keys() {
        let lexicon = "tiny-stable-keys";
        tiny_lexicon(lexicon);
        let position = format!(
            r#""rack":[{S},{E},{A},{T}],"board":{},"lexicon":"{lexicon}","leave":"noleave","rules":"CrosswordGame""#,
            cat_board()
        );
        let kwg = CACHED_KWG.read().unwrap()[lexicon].clone();
        let analyzed = report(
            &do_analyze(
                serde_json::from_str(&format!(
                    r#"{{{position},"count":3,"exchanges":0,"pass_as_candidate":false}}"#
                ))
                .unwrap(),
                &kwg,
            )
            .unwrap(),
        );
        let analyzed_plays = analyzed.as_array().unwrap();
        assert!(!analyzed_plays.is_empty());
        for one in analyzed_plays {
            assert_eq!(
                keys_of(one),
                ["action", "down", "equity", "idx", "lane", "score", "word"]
            );
        }
        let scored = report(
            &do_play_score(
                serde_json::from_str(&format!(
                    r#"{{{position},"plays":[{},{PASS}]}}"#,
                    analyzed[0]
                ))
                .unwrap(),
                &kwg,
            )
            .unwrap(),
        );
        assert_eq!(
            keys_of(&scored[0]),
            [
                "action",
                "canonical",
                "down",
                "equity",
                "idx",
                "invalid_words",
                "lane",
                "result",
                "score",
                "valid",
                "word"
            ]
        );
        assert_eq!(
            keys_of(&scored[1]),
            [
                "action",
                "canonical",
                "equity",
                "invalid_words",
                "result",
                "tiles",
                "valid"
            ]
        );
        let hooked = report(
            &do_hooks(&format!(
                r#"{{"board":{},"lexicon":"{lexicon}","rules":"CrosswordGame"}}"#,
                cat_board()
            ))
            .unwrap(),
        );
        assert_eq!(keys_of(&hooked), ["squares"]);
        assert_eq!(
            keys_of(&hooked["squares"][0]),
            ["across", "col", "down", "row"]
        );
        let sim = cat_sim("tiny-stable-keys-sim");
        let stepped = step(sim, r#"{"iterations":4,"prune":false}"#);
        assert_eq!(
            keys_of(&stepped),
            [
                "candidates",
                "iterations",
                "noise_z",
                "progress",
                "stepped",
                "stopped"
            ]
        );
        let candidate = &stepped["candidates"][0];
        assert_eq!(
            keys_of(candidate),
            [
                "change",
                "deals",
                "equity",
                "exact",
                "leaves",
                "lost",
                "n",
                "objective",
                "play",
                "plies",
                "spread",
                "state",
                "tied",
                "win"
            ]
        );
        assert_eq!(keys_of(&candidate["equity"]), ["mean", "variance"]);
        assert_eq!(
            keys_of(&candidate["plies"][0]),
            ["bingo", "lead", "n", "player", "score"]
        );
        do_sim_free(sim).unwrap();
        let endgame = endgame_of("tiny-stable-keys-end", &[S, E, A, T], &[A, T, E], "").unwrap();
        let solved = endgame_step(endgame, r#"{"ms":60000}"#);
        assert_eq!(
            keys_of(&solved),
            [
                "bag", "depth", "exact", "line", "nodes", "play", "spread", "steps", "stopped",
                "value"
            ]
        );
        assert_eq!(keys_of(&solved["line"][0]), ["play", "value"]);
        do_endgame_free(endgame).unwrap();
    }

    // a request of every field, none missing as read, and each left out in
    // turn refused, the refusal giving its name
    fn refuses_each_left_out(all: serde_json::Value, read: impl Fn(&str) -> Result<(), String>) {
        if let Err(err) = read(&all.to_string()) {
            assert!(!err.contains("missing field"), "{err}");
        }
        for field in keys_of(&all) {
            let mut fewer = all.clone();
            fewer.as_object_mut().unwrap().remove(&field);
            let err = read(&fewer.to_string()).unwrap_err();
            assert!(
                err.contains(&format!("missing field `{field}`")),
                "{field}: {err}"
            );
        }
    }

    fn read_as<T: serde::de::DeserializeOwned>(text: &str) -> Result<(), String> {
        serde_json::from_str::<T>(text)
            .map(drop)
            .map_err(|err| err.to_string())
    }

    #[test]
    fn sim_step_requests_refuse_each_field_left_out() {
        refuses_each_left_out(
            report(&sim_step_request(r#"{"prune":false}"#)),
            read_as::<SimStepRequest>,
        );
    }

    #[test]
    fn threats_requests_refuse_each_field_left_out() {
        refuses_each_left_out(
            report(&threats_request(
                r#"{"board":[],"lexicon":"x","rules":"z"}"#,
            )),
            read_as::<ThreatsRequest>,
        );
    }

    #[test]
    fn threats_step_requests_refuse_each_field_left_out() {
        refuses_each_left_out(
            report(&threats_step_request("{}")),
            read_as::<ThreatsStepRequest>,
        );
    }
}
