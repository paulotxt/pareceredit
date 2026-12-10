//! Loudness of what a filter graph produces, measured by FFmpeg's `ebur128`
//! on the way to nowhere: the first of the two passes of the normalisation.

use std::ffi::OsString;
use std::path::Path;

use ae_analysis::{parse_loudness, Loudness};
use ae_media::{capture_stdout, MediaError};
use ae_tasks::CancelToken;

/// Filters that measure the sound passing through them and print the
/// running results to stdout; append them to the chain to measure.
pub const MEASURE_FILTERS: &str = "ebur128=metadata=1:peak=true,ametadata=mode=print:file=-";

/// Runs the graph in `graph_file` over `inputs` and measures pad `label`,
/// whose chain must end with [`MEASURE_FILTERS`].
pub fn measure_graph(
    ffmpeg: &Path,
    inputs: &[&Path],
    graph_file: &Path,
    label: &str,
    cancel: &CancelToken,
) -> Result<Loudness, MediaError> {
    let mut args: Vec<OsString> = Vec::new();
    for input in inputs {
        args.push("-i".into());
        args.push(input.into());
    }
    args.push("-/filter_complex".into());
    args.push(graph_file.into());
    args.extend(["-map", &format!("[{label}]"), "-f", "null", "-"].map(OsString::from));
    let output = capture_stdout(ffmpeg, args, cancel)?;
    Ok(parse_loudness(&String::from_utf8_lossy(&output)))
}

/// Integrated loudness in LUFS, `None` when there was nothing to measure.
pub fn integrated_lufs(loudness: &Loudness) -> Option<f64> {
    loudness
        .integrated_mlufs
        .map(|milli| f64::from(milli) / 1000.0)
}

/// Highest true peak in dBTP, `None` for digital silence.
pub fn true_peak_dbtp(loudness: &Loudness) -> Option<f64> {
    loudness
        .true_peak_mdbtp
        .map(|milli| f64::from(milli) / 1000.0)
}
