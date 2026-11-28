"""Import a language archive without holding the Tk event loop."""
from pathlib import Path
import re
from threading import Thread

from language_packs import LANGUAGE_LABELS, MODELS, install_language, language_choices, model_store


class LanguageImport:
    def __init__(self, window, events, chooser, button, status):
        self.window = window
        self.events = events
        self.chooser = chooser
        self.button = button
        self.status = status

    def pick(self):
        from tkinter import filedialog

        selected = filedialog.askopenfilename(parent=self.window, title='Импорт языкового пакета',
                                              filetypes=(('Архивы E Voice', '*.zip'),))
        if not selected:
            return
        archive = Path(selected)
        match = re.fullmatch(r'e-voice-language-([a-z]{2})(?: \([0-9]+\))?\.zip', archive.name.lower())
        if match is None or match[1] not in MODELS:
            self.status.set('Выберите архив E-Voice-Language-<язык>.zip.')
            return
        language = match[1]
        self.button.configure(state='disabled')
        self.status.set(f'Устанавливается язык {LANGUAGE_LABELS[language]}…')

        def install():
            try:
                install_language(language, archive, model_store())
                message = f'Язык {LANGUAGE_LABELS[language]} установлен. Выберите его в настройках.'
            except (OSError, ValueError, RuntimeError) as exc:
                message = 'Не удалось установить языковой пакет. ' + str(exc)
            self.events.put(('language_import', message))

        try:
            Thread(target=install, name='EVoice-LanguageImport', daemon=True).start()
        except RuntimeError as exc:
            self.finish('Не удалось начать установку языкового пакета. ' + str(exc))

    def finish(self, message):
        self.chooser.configure(values=tuple(language_choices()))
        self.button.configure(state='normal')
        self.status.set(message)
