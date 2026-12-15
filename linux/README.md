# E-Voice 2.0.0 RC2 · Linux UI21

Тестовая версия для настольного Linux. В приложении 21 язык интерфейса и 21 язык диктовки. Распознавание работает на компьютере. Для записи нужен доступный источник звука PulseAudio или PipeWire с поддержкой PulseAudio. Модель поставляется в комплекте. Подключение к Интернету нужно только при получении зависимостей сборки.

## Запуск

1. Для Debian 13 и Ubuntu 24.04 проверьте архитектуру через `dpkg --print-architecture`. Сверьте скачанный пакет с его контрольной суммой. Выберите один формат.
2. Для DEB установите скачанный файл штатным установщиком и откройте E-Voice в меню приложений. Пакет называется `evoice-ui21`. Команда запуска — `evoice-ui21`.
3. Для переносимой версии распакуйте архив целиком. В терминале перейдите в папку `evoice-ui21` и запустите `./evoice`. Для проверки комплекта есть команда `sha256sum -c SHA256SUMS`. Не перемещайте отдельный файл evoice без модели и библиотек.
4. Отдельно выберите язык меню и диктовки. Для автоматической смены языка делайте паузу около секунды между фразами. Одна запись ограничена пятью минутами. Текст, скопированный в буфер обмена, может быть виден системному менеджеру буфера.

## Управление

Круглая кнопка начинает и останавливает запись. Квадрат означает, что идёт запись, волна означает обработку. Многоточие открывает меню, крестик завершает работу. В настройках выберите источник звука. Последний результат можно скопировать повторно до выхода из программы.

В X11 по умолчанию используются Ctrl+Alt+Пробел и вызов микрофона тройным щелчком в одной точке. В настройках можно изменить сочетание, вернуть исходное и включить скрытие через 10 секунд. Для запуска при входе выберите это действие в настройках. Для переносимого комплекта оставьте папку по тому же пути. Автоматическую вставку включайте отдельно, если она необходима. Проверка активного окна X11 не определяет, в какое поле попадёт текст.
 На Wayland используйте кнопки приложения и Ctrl+V. Для ручной проверки проговорите фразу, остановите запись и проверьте результат в пустом документе. При запуске из консоли программа также обрабатывает файлы WAV без графической сессии.

## Read-only CLI examples

```sh
./evoice --version
./evoice --languages
./evoice --transcribe recording.wav auto
./evoice --transcribe recording.wav ro
```

PCM16 16 kHz mono or stereo, up to five minutes. Exit status 0 means text was returned, 3 means no speech was detected, 2 means invalid arguments and 1 indicates another error.

## Проверка сборки

Use a native amd64 or arm64 Linux host with Rust 1.88, Cargo, C++17, binutils, dpkg-dev, bash, curl, Python 3.10+, GTK3, Cairo, X11, XTest, libxcb, libxcb-xinput0, pulseaudio-utils and gzip. Install Xvfb and xauth for desktop checks. Run `EV_GUI_TEST=1 bash ci/package.sh` from the source tree. The script validates the fixed ORT and model checksums before use. Set EV_CACHE to an absolute directory to reuse the downloads and EV_OFFLINE=1 to forbid downloads. Rust uses no third-party crates. Tests use Google FLEURS audio with attribution in fixtures/ATTRIBUTION.md. No test recordings are bundled. The script creates release candidates in dist/ and evidence in qa/. It does not publish them.

## Distribution

E-Voice uses the MIT license. The bundled GigaAM Multilingual v2 INT4 model and Microsoft ONNX Runtime 1.23.2 have their own notices in model/. The model export is pinned at revision 53046ad3df59d58e398570ab88890a5bf92c8a2d in Muhammadaziz3101/GigaAM-Multilingual-v2-ONNX. The application loads system GTK, X11 and PulseAudio tools separately.

Headless checks render the production Cairo buttons and replay recorded PCM through a simulated input. Test hardware recording, focus, triple click in a document, login and clipboard behavior separately on an interactive desktop.
