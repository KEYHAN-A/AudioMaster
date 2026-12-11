#!/usr/bin/env python3
"""Run reference matching, then conform delivery loudness without re-EQing."""
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def ffmpeg(args):
    result = subprocess.run(
        ["ffmpeg", "-nostdin", "-hide_banner", "-nostats", *args],
        capture_output=True, text=True, check=False,
    )
    if result.returncode:
        raise RuntimeError(f"FFmpeg failed: {result.stderr[-2000:]}")
    return result.stderr


def measure(path):
    log = ffmpeg(["-i", str(path), "-map", "0:a:0", "-af",
                  "loudnorm=I=-23:TP=-1:LRA=7:print_format=json",
                  "-f", "null", "-"])
    values = json.loads(log[log.rfind("{"):log.rfind("}") + 1])
    result = {k: float(values[k]) for k in
              ("input_i", "input_tp", "input_lra", "input_thresh")}
    if not all(math.isfinite(v) for v in result.values()):
        raise ValueError("Cannot normalize silent or unmeasurable audio")
    return result


def render(source, destination, audio_filter, codec="pcm_f32le", rate=None):
    args = ["-y", "-i", str(source), "-map", "0:a:0", "-af", audio_filter,
            "-c:a", codec]
    if rate is not None:
        args += ["-ar", str(rate)]
    ffmpeg([*args, str(destination)])


def conform(source, destination, target, ceiling, bit_depth, work):
    """Prefer constant gain; use dynamic limiting only if headroom requires it."""
    import soundfile as sf

    warnings = []
    measured = measure(source)
    gain = target - measured["input_i"]
    bounded_gain = max(-24.0, min(24.0, gain))
    if bounded_gain != gain:
        warnings.append("Loudness correction limited to 24 dB")
    # Reserve small headroom for quantization and meter rounding.
    render_ceiling = ceiling - 0.15
    filter_ceiling = max(-9.0, render_ceiling)
    safe_gain = min(bounded_gain, render_ceiling - measured["input_tp"])
    candidate = work / "conformed.wav"
    rate = sf.info(str(source)).samplerate
    if bounded_gain == gain and safe_gain < gain:
        # Dynamic loudnorm can alter transients. Do not pretend it was
        # transparent gain, and fail without publishing if processing fails.
        lra = max(1.0, min(50.0, measured["input_lra"]))
        filt = (f"loudnorm=I={target}:TP={filter_ceiling}:LRA={lra}:"
                f"measured_I={measured['input_i']}:"
                f"measured_TP={measured['input_tp']}:"
                f"measured_LRA={measured['input_lra']}:"
                f"measured_thresh={measured['input_thresh']}:linear=false")
        render(source, candidate, filt, rate=rate)
        warnings.append("True-peak headroom required dynamic loudness processing")
    else:
        render(source, candidate, f"volume={safe_gain}dB", rate=rate)

    # Resampling after loudnorm can create new intersample peaks.
    report = measure(candidate)
    correction = min(0.0, render_ceiling - report["input_tp"])
    codec = {16: "pcm_s16le", 24: "pcm_s24le", 32: "pcm_f32le"}[bit_depth]
    render(candidate, destination, f"volume={correction}dB", codec, rate)
    final = measure(destination)
    if final["input_tp"] > ceiling:
        raise ValueError("Matchering output exceeds the requested true-peak ceiling")
    if abs(final["input_i"] - target) > 1.0:
        warnings.append(f"Loudness target missed: {final['input_i']:.2f} LUFS "
                        f"vs {target:.2f}; preserving true-peak ceiling")
    return warnings


def main():
    try:
        request = json.loads(sys.argv[1])
        target = Path(request["target"])
        reference = Path(request["reference"])
        output = Path(request["output"])
        bit_depth = request.get("bit_depth", 24)
        # Legacy direct callers omitted both fields and requested reference-only
        # mastering. Keep that behavior; the Rust backend always sends both.
        legacy = "target_lufs" not in request and "true_peak_ceiling" not in request
        if not legacy:
            target_lufs = float(request["target_lufs"])
            ceiling = float(request["true_peak_ceiling"])
            if not math.isfinite(target_lufs) or not -24 <= target_lufs <= -5:
                raise ValueError("Target LUFS must be between -24 and -5")
            if not math.isfinite(ceiling) or not -9 <= ceiling <= -1:
                raise ValueError("True-peak ceiling must be between -9 and -1 dBTP")
        if bit_depth not in (16, 24, 32):
            raise ValueError("Unsupported bit depth")
        if request.get("no_limiter", False):
            raise ValueError("Matchering cannot guarantee limiter-free processing")
        if not target.is_file() or not reference.is_file():
            raise ValueError("Target and reference must be existing files")
        if output.resolve() in (target.resolve(), reference.resolve()):
            raise ValueError("Output must not overwrite target or reference")
        if output.exists() and any(os.path.samefile(output, p) for p in (target, reference)):
            raise ValueError("Output must not alias target or reference")

        import matchering as mg
        mg.log(lambda msg: sys.stderr.write(f"[matchering] {msg}\n"))
        # Float intermediate prevents premature quantization; do not call the
        # nonexistent mg.pcm32 helper. The result stays in the Matchering path.
        with tempfile.TemporaryDirectory(prefix=".matchering-", dir=output.parent) as temp:
            work = Path(temp)
            matched = work / "matched.wav"
            final = work / "final.wav"
            if legacy:
                subtype = {16: "PCM_16", 24: "PCM_24", 32: "FLOAT"}[bit_depth]
                mg.process(target=str(target), reference=str(reference),
                           results=[mg.Result(str(final), subtype)])
                warnings = []
            else:
                mg.process(target=str(target), reference=str(reference),
                           results=[mg.Result(str(matched), "FLOAT")])
                warnings = conform(matched, final, target_lufs, ceiling, bit_depth, work)
            os.replace(final, output)
        print(json.dumps({"output": str(output), "bit_depth": bit_depth,
                          "message": f"Matchering completed: matched to reference ({reference.name})",
                          "warnings": warnings}))
    except Exception as exc:
        print(json.dumps({"error": str(exc)}))
        sys.exit(1)


if __name__ == "__main__":
    main()
