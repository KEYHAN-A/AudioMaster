"""Regression tests using the real Matchering 2.0.6 bridge and FFmpeg."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import soundfile as sf

from matchering_bridge import measure


class MatcheringLoudnessTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory()
        cls.directory = Path(cls.temp.name)
        cls.target = cls.directory / "target with spaces.wav"
        cls.reference = cls.directory / "reference é.wav"
        for path, amplitude, seed in ((cls.target, .15, 42), (cls.reference, .45, 123)):
            subprocess.run([
                "ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                f"anoisesrc=color=pink:amplitude={amplitude}:duration=20:seed={seed}",
                "-af", "pan=stereo|c0=c0|c1=0.8*c0", "-c:a", "pcm_s24le",
                str(path),
            ], check=True)

    @classmethod
    def tearDownClass(cls):
        cls.temp.cleanup()

    def invoke(self, target_lufs, name, env=None, legacy=False, **overrides):
        output = self.directory / name
        request = dict(target=str(self.target), reference=str(self.reference),
                       output=str(output), target_lufs=target_lufs,
                       true_peak_ceiling=-1.0, bit_depth=24, no_limiter=False)
        request.update(overrides)
        if legacy:
            del request["target_lufs"]
            del request["true_peak_ceiling"]
        result = subprocess.run([
            sys.executable, str(Path(__file__).with_name("matchering_bridge.py")),
            json.dumps(request),
        ], capture_output=True, text=True, env=env)
        return result, json.loads(result.stdout), output

    def test_absolute_targets_and_formats(self):
        values = []
        for lufs, depth, subtype in ((-14, 24, "PCM_24"), (-10, 16, "PCM_16"),
                                     (-20, 32, "FLOAT")):
            with self.subTest(lufs=lufs, depth=depth):
                result, response, path = self.invoke(lufs, f"out{depth}.wav", bit_depth=depth)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn("Matchering completed", response["message"])
                report = measure(path)
                self.assertAlmostEqual(report["input_i"], lufs, delta=1.0)
                self.assertLessEqual(report["input_tp"], -1.0)
                info = sf.info(str(path))
                self.assertEqual(info.subtype, subtype)
                self.assertEqual(info.samplerate, 44100)
                self.assertEqual(info.channels, 2)
                values.append(report["input_i"])
        self.assertGreater(abs(values[0] - values[1]), 2.0)

    def test_legacy_request_preserves_reference_only_mastering(self):
        import matchering as mg
        import numpy as np

        expected = self.directory / "legacy-expected.wav"
        mg.process(target=str(self.target), reference=str(self.reference),
                   results=[mg.pcm24(str(expected))])
        result, response, path = self.invoke(None, "legacy.wav", legacy=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual(response["warnings"], [])
        actual, rate = sf.read(path)
        original, expected_rate = sf.read(expected)
        self.assertEqual(rate, expected_rate)
        np.testing.assert_allclose(actual, original, atol=1e-6, rtol=0)

    def test_minimum_ceiling_with_dynamic_processing(self):
        result, response, path = self.invoke(-5, "low-ceiling.wav",
                                             true_peak_ceiling=-9.0)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertLessEqual(measure(path)["input_tp"], -9.0)
        self.assertTrue(response["warnings"])

    def test_infeasible_target_warns_and_respects_peak(self):
        result, response, path = self.invoke(-5, "hot.wav")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        report = measure(path)
        self.assertLessEqual(report["input_tp"], -1.0)
        self.assertTrue(any("dynamic" in w for w in response["warnings"]))
        if abs(report["input_i"] + 5) > 1:
            self.assertTrue(any("target missed" in w for w in response["warnings"]))

    def test_invalid_requests_preserve_existing_output(self):
        path = self.directory / "existing.wav"
        path.write_bytes(b"existing output")
        for overrides in ({"no_limiter": True}, {"bit_depth": 8},
                          {"reference": "missing.wav"}, {"true_peak_ceiling": 0},
                          {"target_lufs": None}, {"target_lufs": -30}):
            # Avoid duplicate keyword values when overriding the target.
            request = dict(overrides)
            lufs = request.pop("target_lufs", -14)
            result, response, _ = self.invoke(lufs, path.name, **request)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("error", response)
            self.assertEqual(path.read_bytes(), b"existing output")

    def test_missing_ffmpeg_fails_without_publishing(self):
        path = self.directory / "ffmpeg-failure.wav"
        path.write_bytes(b"existing output")
        env = dict(os.environ, PATH=str(self.directory))
        result, response, _ = self.invoke(-14, path.name, env=env)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("error", response)
        self.assertEqual(path.read_bytes(), b"existing output")
        self.assertFalse(list(self.directory.glob(".matchering-*")))

    def test_codec_headroom(self):
        result, response, path = self.invoke(-14, "codec-headroom.wav",
                                             true_peak_ceiling=-2.0)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertLessEqual(measure(path)["input_tp"], -2.0)

    def test_silence_rejected(self):
        silent = self.directory / "silence.wav"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "anullsrc=r=44100:cl=stereo", "-t", "2", str(silent)], check=True)
        with self.assertRaises(ValueError):
            measure(silent)

    def test_no_source_overwrite(self):
        before = self.target.read_bytes()
        result, response, _ = self.invoke(-14, self.target.name)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("error", response)
        self.assertEqual(self.target.read_bytes(), before)


if __name__ == "__main__":
    unittest.main()
