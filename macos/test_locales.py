"""Verify all menu, preferences, status and system permission translations."""
import json
import re
import unittest
from pathlib import Path

MAC = Path(__file__).resolve().parent
RESOURCES = MAC / "Resources"
# Language tags in the GigaAM Multilingual v2 RNNT model.
LANGUAGES = set("ru en de es fr it nl pl pt ro az ba be hy ka ky kk tg tk tt uz".split())
KEYS = set("""
ready recording working permission start stop cancel settings quit interface speech shortcut
automaticPaste pasteHelp micError audioError engineError empty copied pasteSent
clipboardError shortcutError openAccess openMicrophone onDevice done auto limit
autoHide close copy dictation disableTriple enableTriple lastText launchAtLogin loginError loginSettings microphone reset save showMic systemDefault systemUI tripleClick tripleHelp version
""".split())


def unique_pairs(pairs):
    obj = dict(pairs)
    if len(obj) != len(pairs):
        raise ValueError("duplicate translation key")
    return obj


def read_table(code):
    file = RESOURCES / f"{code}.lproj" / "Localizable.json"
    return json.loads(file.read_text(encoding="utf-8"), object_pairs_hook=unique_pairs)


class LocaleTests(unittest.TestCase):
    def test_model_language_coverage(self):
        folders = {f.stem for f in RESOURCES.glob("*.lproj") if f.is_dir()}
        self.assertEqual(folders, LANGUAGES)
        source = (MAC / "ui" / "Locales.swift").read_text(encoding="utf-8")
        codes = re.findall(r'"([a-z]{2})": "[^"]+"', source)
        self.assertEqual(sorted(codes), sorted(LANGUAGES))

    def test_ui_key_coverage(self):
        # Some keys are selected dynamically, e.g. recording or error states.
        for source in (MAC / "ui").glob("*.swift"):
            literals = re.findall(r'L10n\.text\("([^"]+)"\)', source.read_text(encoding="utf-8"))
            self.assertFalse(set(literals) - KEYS, source.name)
        english = read_table("en")
        for code in sorted(LANGUAGES):
            with self.subTest(code=code):
                row = read_table(code)
                self.assertEqual(set(row), KEYS)
                for key, value in row.items():
                    self.assertIsInstance(value, str, key)
                    self.assertTrue(value and value == value.strip(), key)
                    self.assertNotIn("\ufffd", value)
                    self.assertNotEqual(value, key)
                self.assertIn("macOS", row["systemUI"])
                self.assertIn("10", row["autoHide"])
                self.assertNotIn("Windows", str(row))
                self.assertIn("5", row["limit"])
                self.assertIn("E-Voice", row["quit"])
                if code != "en":
                    self.assertNotEqual(row, english)

    def test_microphone_usage_prompts(self):
        prompts = set()
        for code in sorted(LANGUAGES):
            with self.subTest(code=code):
                path = RESOURCES / f"{code}.lproj" / "InfoPlist.strings"
                data = path.read_text(encoding="utf-8").strip()
                self.assertRegex(data, r'^"NSMicrophoneUsageDescription" = "[^"]+";$')
                self.assertIn("E-Voice", data)
                self.assertIn("Mac", data)
                self.assertNotIn(data, prompts)
                prompts.add(data)


if __name__ == "__main__":
    unittest.main()
