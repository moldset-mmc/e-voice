import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from language_packs import LanguageModel, install_language, installed_directory


class TestLanguagePacks(unittest.TestCase):
    def setUp(self):
        self.temp = TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.weights = b'known model bytes'
        checksum = hashlib.sha256(self.weights).hexdigest()
        model = LanguageModel('Test Romanian', 'ctc', '', (('model.onnx', len(self.weights), checksum),))
        self.models = patch.dict('language_packs.MODELS', {'ro': model})
        self.models.start()
        self.addCleanup(self.models.stop)

    def archive(self, weights, extra=None):
        path = self.root / 'pack.zip'
        with ZipFile(path, 'w') as output:
            output.writestr('model.onnx', weights)
            output.writestr('LICENSE.txt', 'Test licence')
            output.writestr('NOTICE.txt', 'Test attribution')
            if extra:
                output.writestr(extra, 'Unexpected file')
        return path

    def test_install_is_retryable_and_revision_specific(self):
        archive = self.archive(self.weights)
        destination = install_language('ro', archive, self.root / 'installed')
        self.assertEqual(destination, installed_directory('ro', self.root / 'installed'))
        self.assertEqual((destination / 'model.onnx').read_bytes(), self.weights)
        self.assertEqual(install_language('ro', archive, self.root / 'installed'), destination)

    def test_rejects_changed_or_extra_files_without_publishing_a_directory(self):
        destination = installed_directory('ro', self.root / 'installed')
        with self.assertRaises(ValueError):
            install_language('ro', self.archive(self.weights, 'unrelated.txt'), self.root / 'installed')
        with self.assertRaises(ValueError):
            install_language('ro', self.archive(bytes(len(self.weights))), self.root / 'installed')
        self.assertFalse(destination.exists())
