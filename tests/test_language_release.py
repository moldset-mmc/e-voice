import unittest

from tools.check_language_release import DICTATION_CHECKS, PLATFORMS, validate_evidence


class TestLanguageRelease(unittest.TestCase):
    def setUp(self):
        self.evidence = {
            'release': 'v1.2.0',
            'candidate': 'd' * 40,
            'reviewed_by': 'release tester',
            'installations': {target: {'installed_and_launched': True, 'notes': 'Test installer opened'}
                              for target in PLATFORMS},
            'dictation': {locale: dict.fromkeys(DICTATION_CHECKS, True) |
                         {'platform': 'Windows-x64', 'notes': 'Release checklist passed'}
                         for locale in ('en', 'ru', 'ro-MD', 'ro-RO')},
        }

    def test_accepts_a_complete_record(self):
        self.assertEqual(validate_evidence(self.evidence, 'v1.2.0', ('en', 'ru', 'ro')), 'd' * 40)

    def test_refuses_unverified_regional_variant(self):
        self.evidence['dictation']['ro-MD']['names_and_numbers'] = False
        with self.assertRaisesRegex(ValueError, 'ro-MD'):
            validate_evidence(self.evidence, 'v1.2.0', ('en', 'ru', 'ro'))

    def test_refuses_missing_installation_and_stale_record(self):
        with self.assertRaisesRegex(ValueError, 'v1.2.1'):
            validate_evidence(self.evidence, 'v1.2.1', ('en', 'ru'))
        del self.evidence['installations']['macOS-arm64']
        with self.assertRaisesRegex(ValueError, 'macOS-arm64'):
            validate_evidence(self.evidence, 'v1.2.0', ('en', 'ru'))
