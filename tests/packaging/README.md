# Проверка переносимой Windows x64 сборки EVoice

## Сборка

Используйте `rust-rewrite`, PowerShell 7, Rust для `x86_64-pc-windows-msvc` и
Visual Studio Build Tools с MSVC x64 и Windows SDK. `build.ps1` использует
`Cargo.lock` и локальный `.cargo-home`. Для пустого кеша из корня проекта
выполните `cargo fetch --locked --target x86_64-pc-windows-msvc` с `CARGO_HOME`,
указывающим на `.cargo-home` проекта. Скрипт проверяет SHA-256 архива sherpa-onnx
и всех четырёх файлов модели. Полный комплект модели можно взять из
проверенного ZIP и распаковать в отдельный каталог.

В отдельном PowerShell 7, стоя в родительской папке `rust-rewrite`, запустите
сборку с заведомо конфликтующими настройками Cargo. Замените `C:\EVoiceQA\model`
на путь к полному комплекту модели, а `crt-check` должен быть новым каталогом.

```powershell
$env:CARGO_BUILD_TARGET = 'i686-pc-windows-msvc'
$env:CARGO_ENCODED_RUSTFLAGS = '-Ctarget-feature=-crt-static'
$env:SHERPA_ONNX_LIB_DIR = 'unused-native-library-override'
& .\rust-rewrite\build.ps1 -ModelDir C:\EVoiceQA\model -OutputDir crt-check
```

Скрипт выпускает `rust-rewrite\crt-check\EVoice-portable.zip` с бинарником x64
и статическим CRT. `dumpbin /imports` проверяет обычные и отложенные импорты.
Сборка прерывается при импорте `VCRUNTIME*`, `MSVCP*`, `ucrtbase.dll`,
`api-ms-win-crt-*` или внешней DLL движка. CI выполняет ту же сборку из
родительской папки, распаковывает ZIP и проверяет контрольный WAV.

## Запуск на чистой Windows

Возьмите чистый снимок Windows 10/11 x64 без установленного Visual C++
Redistributable. Скопируйте в гостя ZIP, `Test-PortableZip.ps1` и
`tests/fixtures/russian-example.wav`. Сверьте SHA-256 ZIP с результатом
сборки и отключите сеть гостя. Из папки с этими файлами запустите штатный
64-разрядный Windows PowerShell.

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\Test-PortableZip.ps1 -ZipPath .\EVoice-portable.zip -WavPath .\russian-example.wav -ExtractTo .\unpacked -RequireNoVCRedist
```

Успешная проверка выводит `transcribe OK`, версию Windows и хеши ZIP и EXE.
`-RequireNoVCRedist` проверяет ключ x64 VC++ 14.x и наличие `vcruntime140*.dll`
и `msvcp140*.dll` в системном каталоге. Проверка пропускает штатные библиотеки CLR
с суффиксом `_clr0400.dll`. UCRT также входит в ОС. Для проверки
интерфейса дважды щёлкните `unpacked\EVoice\evoice.exe`, дождитесь плавающего
микрофона и закройте программу через его контекстное меню.

Тот же сценарий без `-RequireNoVCRedist` годится для проверки ZIP на машине
с инструментами сборки. Для каждого запуска укажите новый каталог `-ExtractTo`.
