//! C-style exports for the WebAssembly build. JavaScript writes its inputs
//! into the module's memory with [`ae_alloc`] and reads the canvas back
//! through [`ae_canvas_pixels`].
//!
//! Sprint 0 exposes the fixed demo block used to compare native and wasm
//! output; the real block description arrives with the preview in Sprint 4.

use std::cell::RefCell;

use crate::{Canvas, Engine};

struct State {
    engine: Engine,
    canvas: Canvas,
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
    };
    STATE.with_borrow_mut(|slot| *slot = Some(state));
}

/// Clears the canvas and draws the demo block with `active_word` highlighted
/// (a negative value highlights nothing). Does nothing before [`ae_init`].
#[unsafe(no_mangle)]
pub extern "C" fn ae_render_demo(active_word: i32) {
    STATE.with_borrow_mut(|slot| {
        if let Some(State { engine, canvas }) = slot {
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
