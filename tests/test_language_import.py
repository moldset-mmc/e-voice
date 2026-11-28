from pathlib import Path
from queue import Queue
import unittest
from unittest.mock import Mock, patch

from language_import import LanguageImport


class TestLanguageImport(unittest.TestCase):
    @patch('language_import.install_language')
    @patch('tkinter.filedialog.askopenfilename', return_value='E-Voice-Language-ro (1).zip')
    def test_imports_an_archive_without_requiring_a_restart(self, picker, install):
        events, chooser, button, status = Queue(), Mock(), Mock(), Mock()
        importer = LanguageImport(Mock(), events, chooser, button, status)
        importer.pick()
        picker.assert_called_once()
        button.configure.assert_called_once_with(state='disabled')
        event, message = events.get(timeout=2)
        self.assertEqual(event, 'language_import')
        self.assertEqual(install.call_args.args[:2], ('ro', Path('E-Voice-Language-ro (1).zip')))
        with patch('language_import.language_choices', return_value={'Română': 'ro'}):
            importer.finish(message)
        chooser.configure.assert_called_once_with(values=('Română',))
        button.configure.assert_called_with(state='normal')
