import unittest

from tools.language_downloads import language_downloads


def asset(name, count, state='uploaded'):
    return {'name': name, 'download_count': count, 'state': state}


class TestLanguageDownloads(unittest.TestCase):
    def test_only_counts_published_language_archives(self):
        result = language_downloads({
            'tag_name': 'v1.1.5',
            'assets': [
                asset('E-Voice-Setup-x64.exe', 100),
                asset('E-Voice-Language-ro.zip', 24),
                asset('E-Voice-Language-es.zip', 0),
                asset('E-Voice-Language-fr.zip', 7, state='starter'),
                asset('E-Voice-Language-de.zip.sha256', 34),
            ],
        })
        self.assertEqual(result['language_archive_downloads'], {
            'en': None, 'ru': None, 'ro': 24, 'es': 0, 'fr': None, 'de': None,
        })

    def test_rejects_duplicate_or_invalid_counts(self):
        for duplicates in (
            [asset('E-Voice-Language-ro.zip', 1), asset('E-Voice-Language-ro.zip', 2)],
            [asset('E-Voice-Language-ro.zip', -1)],
        ):
            with self.assertRaises(ValueError):
                language_downloads({'tag_name': 'v1.1.5', 'assets': duplicates})
