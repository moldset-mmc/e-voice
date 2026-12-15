import Foundation

/// The UI and the speech recognizer can use different languages.
/// Codes are the ISO 639-1 tags supported by GigaAM Multilingual v2.
enum L10n {
    private static let preference = "EVoice.interfaceLanguage"
    private static let names = [
        "az": "Azərbaycanca", "ba": "Башҡортса", "be": "Беларуская",
        "de": "Deutsch", "en": "English", "es": "Español", "fr": "Français",
        "hy": "Հայերեն", "it": "Italiano", "ka": "ქართული", "kk": "Қазақша",
        "ky": "Кыргызча", "nl": "Nederlands", "pl": "Polski", "pt": "Português",
        "ro": "Română", "ru": "Русский", "tg": "Тоҷикӣ", "tk": "Türkmençe",
        "tt": "Татарча", "uz": "O‘zbekcha"
    ]

    static let languages = names.keys.sorted()

    /// The stored selection remains "auto" when the OS determines the UI language.
    static var language: String {
        get {
            let code = UserDefaults.standard.string(forKey: preference) ?? "auto"
            return names[code] == nil ? "auto" : code
        }
        set {
            if names[newValue] != nil {
                UserDefaults.standard.set(newValue, forKey: preference)
            } else {
                UserDefaults.standard.removeObject(forKey: preference)
            }
        }
    }

    static func resolve(_ selection: String, preferred: [String]) -> String {
        if names[selection] != nil { return selection }
        for tag in preferred {
            let code = tag.prefix { $0 != "-" && $0 != "_" }.lowercased()
            if names[code] != nil { return code }
        }
        return "en"
    }

    static var current: String {
        resolve(language, preferred: Locale.preferredLanguages)
    }

    // Use the exact folder to avoid an implicit fallback to a different .lproj.
    private static let tables: [String: [String: String]] = {
        var result = [String: [String: String]]()
        guard let root = Bundle.main.resourceURL else { return result }
        let decoder = JSONDecoder()
        for code in languages {
            let url = root.appendingPathComponent(code + ".lproj")
                .appendingPathComponent("Localizable.json")
            if let data = try? Data(contentsOf: url),
               let table = try? decoder.decode([String: String].self, from: data) {
                result[code] = table
            }
        }
        return result
    }()

    static func text(_ key: String) -> String {
        tables[current]?[key] ?? tables["en"]?[key] ?? key
    }

    static func name(_ code: String) -> String {
        code == "auto" ? text("auto") : (names[code] ?? code)
    }

    /// Verify the actual packaged resources and language selection on both Macs.
    static func validate() -> Bool {
        guard languages.count == 21, tables.count == languages.count,
              let english = tables["en"], !english.isEmpty,
              resolve("auto", preferred: ["ja", "ro-MD", "en"]) == "ro",
              resolve("auto", preferred: ["pt_BR"]) == "pt",
              resolve("auto", preferred: ["zh-Hans"]) == "en",
              resolve("ru", preferred: ["de-DE"]) == "ru" else { return false }
        let expected = Set(english.keys)
        for code in languages {
            guard let row = tables[code], Set(row.keys) == expected,
                  row.values.allSatisfy({ !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }),
                  resolve(code, preferred: []) == code else { return false }
        }
        return true
    }
}
