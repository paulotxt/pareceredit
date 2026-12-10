//! C-style exports for the WebAssembly build. JavaScript writes its inputs
//! into the module's memory with [`ae_alloc`] and reads the canvas back
//! through [`ae_canvas_pixels`].
//!
//! Two uses: the fixed demo block of the Sprint 0 comparison
//! (`ae_init`, `ae_render_demo`), and the preview of a real video
//! (`ae_new_engine`, `ae_add_font`, `ae_resize`, `ae_set_scene`,
//! `ae_render_at`).

use std::cell::RefCell;

use crate::{Canvas, Engine, FrameKey, Scene};

struct State {
    engine: Engine,
    canvas: Canvas,
    scene: Option<Scene>,
    /// What the canvas shows now: `None` when unknown (just cleared or
    /// resized), `Some(None)` when it is empty.
    shown: Option<Option<FrameKey>>,
}

thread_local! {
    // A wasm module instance is single-threaded: one engine per instance.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Reserves `len` bytes inside the module and returns their address.
#[unsafe(no_mangle)]
pub extern "C" fn ae_alloc(len: usize) -> *mut u8 {
    let mut bytes = Vec::<u8>::with_capacity(len);
    let pointer = bytes.as_mut_ptr();
    std::mem::forget(bytes);
    pointer
}

/// Creates the engine with one font and a transparent canvas.
///
/// # Safety
/// `font` must come from [`ae_alloc`] called with `font_len`, with all
/// `font_len` bytes written. The module takes ownership of the allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ae_init(font: *mut u8, font_len: usize, width: u32, height: u32) {
    // SAFETY: guaranteed by the caller, as documented above.
    let font = unsafe { Vec::from_raw_parts(font, font_len, font_len) };
    let state = State {
        engine: Engine::new([font]),
        canvas: Canvas::new(width, height),
        scene: None,
        shown: None,
    };
    STATE.with_borrow_mut(|slot| *slot = Some(state));
}

/// Clears the canvas and draws the demo block with `active_word` highlighted
/// (a negative value highlights nothing). Does nothing before [`ae_init`].
#[unsafe(no_mangle)]
pub extern "C" fn ae_render_demo(active_word: i32) {
    STATE.with_borrow_mut(|slot| {
        if let Some(State { engine, canvas, .. }) = slot {
            canvas.clear();
            let block = crate::demo::block(canvas, usize::try_from(active_word).ok());
            engine.render(&block, canvas);
        }
    });
}

/// Address of the canvas pixels (RGBA, `width * height * 4` bytes), or null
/// before [`ae_init`]. Valid until the next call to [`ae_init`].
#[unsafe(no_mangle)]
pub extern "C" fn ae_canvas_pixels() -> *const u8 {
    STATE.with_borrow(|slot| {
        slot.as_ref()
            .map_or(std::ptr::null(), |state| state.canvas.pixels().as_ptr())
    })
}

/// Takes ownership of `len` bytes written at `pointer` (from [`ae_alloc`]).
///
/// # Safety
/// `pointer` must come from [`ae_alloc`] called with `len`, all bytes written.
unsafe fn take(pointer: *mut u8, len: usize) -> Vec<u8> {
    // SAFETY: guaranteed by the caller, as documented above.
    unsafe { Vec::from_raw_parts(pointer, len, len) }
}

/// Creates an engine without fonts and an empty canvas, dropping any
/// previous one.
#[unsafe(no_mangle)]
pub extern "C" fn ae_new_engine() {
    let state = State {
        engine: Engine::new([]),
        canvas: Canvas::new(0, 0),
        scene: None,
        shown: None,
    };
    STATE.with_borrow_mut(|slot| *slot = Some(state));
}

/// Adds a font file (TTF or OTF) to the engine.
///
/// # Safety
/// As for [`take`]. The module takes ownership of the allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ae_add_font(font: *mut u8, len: usize) {
    // SAFETY: guaranteed by the caller, as documented above.
    let font = unsafe { take(font, len) };
    STATE.with_borrow_mut(|slot| {
        if let Some(state) = slot {
            state.engine.add_font(font);
        }
    });
}

/// Makes the canvas `width` x `height`, transparent.
#[unsafe(no_mangle)]
pub extern "C" fn ae_resize(width: u32, height: u32) {
    STATE.with_borrow_mut(|slot| {
        if let Some(state) = slot {
            state.canvas = Canvas::new(width, height);
            state.shown = None;
        }
    });
}

/// Replaces the scene with the JSON at `json` (a [`Scene`]). Returns 0 when
/// it was accepted, 1 when the JSON is not a valid scene, 2 without engine.
///
/// # Safety
/// As for [`take`]. The module takes ownership of the allocation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ae_set_scene(json: *mut u8, len: usize) -> u32 {
    // SAFETY: guaranteed by the caller, as documented above.
    let bytes = unsafe { take(json, len) };
    let scene = match serde_json::from_slice::<Scene>(&bytes) {
        Ok(scene) if scene.template.validate().is_ok() => scene,
        _ => return 1,
    };
    STATE.with_borrow_mut(|slot| match slot {
        Some(state) => {
            state.scene = Some(scene);
            state.shown = None;
            0
        }
        None => 2,
    })
}

/// Brings the canvas to the frame at `at_us` (output time). Returns 0 when
/// it is now empty, 1 when it now shows a block, and 2 when it already
/// showed that frame and was left as it was: the caller copies the pixels
/// only when the answer is 0 or 1.
#[unsafe(no_mangle)]
pub extern "C" fn ae_render_at(at_us: i64) -> u32 {
    STATE.with_borrow_mut(|slot| {
        let Some(State {
            engine,
            canvas,
            scene: Some(scene),
            shown,
        }) = slot
        else {
            return 0;
        };
        let key = scene.frame_key(at_us);
        if shown.as_ref() == Some(&key) {
            return 2;
        }
        canvas.clear();
        let drawn = key.is_some() && engine.render_scene(scene, at_us, canvas).is_some();
        *shown = Some(key);
        u32::from(drawn)
    })
}
