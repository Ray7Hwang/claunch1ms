//! Languages, and every text the program shows.

use serde::{Deserialize, Serialize};

/// An interface language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-TW")]
    TraditionalChinese,
    #[serde(rename = "zh-CN")]
    SimplifiedChinese,
}

impl Language {
    pub const ALL: [Language; 3] =
        [Language::English, Language::TraditionalChinese, Language::SimplifiedChinese];

    /// The language for a locale name such as `zh-Hant-HK`, `zh-CN` or `de-DE`.
    pub fn from_locale(locale: &str) -> Language {
        let locale = locale.to_ascii_lowercase().replace('_', "-");
        let mut parts = locale.split('-');
        if parts.next() != Some("zh") {
            return Language::English;
        }
        match parts.next() {
            Some("hant" | "tw" | "hk" | "mo") => Language::TraditionalChinese,
            _ => Language::SimplifiedChinese,
        }
    }

    /// Its name in itself.
    pub fn name(self) -> &'static str {
        self.pick(["English", "繁體中文", "简体中文"])
    }

    /// The one of English, Traditional and Simplified Chinese that is this.
    pub fn pick<T>(self, [en, zh_tw, zh_cn]: [T; 3]) -> T {
        match self {
            Language::English => en,
            Language::TraditionalChinese => zh_tw,
            Language::SimplifiedChinese => zh_cn,
        }
    }

    pub fn texts(self) -> &'static Texts {
        self.pick([&EN, &ZH_TW, &ZH_CN])
    }
}

/// Put `values` in place of the `{}`s of a text, in order.
pub fn fill(text: &str, values: &[&str]) -> String {
    let mut parts = text.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    let mut values = values.iter();
    for part in parts {
        out.push_str(values.next().copied().unwrap_or("{}"));
        out.push_str(part);
    }
    out
}

macro_rules! texts {
    ($($name:ident: $en:literal, $tw:literal, $cn:literal;)*) => {
        #[derive(Debug)]
        pub struct Texts { $(pub $name: &'static str,)* }
        const EN: Texts = Texts { $($name: $en,)* };
        const ZH_TW: Texts = Texts { $($name: $tw,)* };
        const ZH_CN: Texts = Texts { $($name: $cn,)* };
        #[cfg(test)]
        const NAMES: &[(&str, [&str; 3])] = &[$((stringify!($name), [$en, $tw, $cn]),)*];
    };
}

texts! {
    // The tray icon.
    open: "Open", "開啟", "打开";
    settings: "Settings", "設定", "设置";
    pause: "Pause mouse and hotkeys", "暫停滑鼠和快速鍵", "暂停鼠标和热键";
    quit: "Quit", "結束", "退出";
    paused: "paused", "已暫停", "已暂停";
    keeps_crashing:
        "claunch1ms keeps ending unexpectedly and will not be started again. The log beside its config may say why.",
        "claunch1ms 一再意外結束，不再自動重新啟動。設定檔旁的記錄檔可能有原因。",
        "claunch1ms 多次意外退出，不再自动重启。配置文件旁边的日志里可能有原因。";
    hotkey_taken:
        "{} is taken by another program. Quit that program, or choose another hotkey in the settings.",
        "{} 已被其他程式佔用。請結束該程式，或在設定裡換一個快速鍵。",
        "{} 已被其他程序占用。请退出那个程序，或在设置里换一个热键。";
    config_damaged:
        "config.toml cannot be read ({}). The last good version is in use.",
        "config.toml 無法讀取（{}），目前使用上一個正常的版本。",
        "config.toml 无法读取（{}），正在使用上一个正常的版本。";
    not_saved: "The change could not be saved: {}", "變更無法儲存：{}", "修改保存失败：{}";

    // The launcher.
    search: "Search", "搜尋", "搜索";
    nothing_found: "Nothing found", "找不到", "没有找到";
    empty_page:
        "Drop programs, files, folders or links here",
        "把程式、檔案、資料夾或網址拖到這裡",
        "把程序、文件、文件夹或网址拖到这里";
    pin: "Keep open", "保持顯示", "保持显示";
    run_as_admin: "Run as administrator", "以系統管理員身分執行", "以管理员身份运行";
    open_location: "Open file location", "開啟檔案位置", "打开文件所在位置";
    copy_path: "Copy path", "複製路徑", "复制路径";
    edit: "Properties…", "內容…", "属性…";
    remove: "Remove", "移除", "移除";
    removed: "Removed {}", "已移除 {}", "已移除 {}";
    added: "Added {}", "已新增 {}", "已添加 {}";
    added_many: "Added {} items", "已新增 {} 個項目", "已添加 {} 个项目";
    undo: "Undo", "復原", "撤销";
    new_item: "New item…", "新增項目…", "新建项目…";
    paste: "Paste", "貼上", "粘贴";
    new_page: "New page", "新增頁面", "新建页面";
    page_number: "Page {}", "頁面 {}", "页面 {}";
    fit_window: "Fit the window to the icons", "視窗配合所有圖示", "窗口适应全部图标";
    edit_pages: "Edit pages…", "編輯頁面…", "编辑页面…";
    move_to: "Move to page", "移到頁面", "移到页面";
    open_with: "Open with {}", "用 {} 開啟", "用 {} 打开";
    add_here: "Add here", "新增到這裡", "添加到这里";
    imported:
        "Took over {} items from CLaunch",
        "已從 CLaunch 匯入 {} 個項目",
        "已从 CLaunch 导入 {} 个项目";
    cannot_open: "“{}” could not be opened.\n\n{}", "無法開啟「{}」。\n\n{}", "无法打开“{}”。\n\n{}";
    no_target: "It has no target.", "沒有設定目標。", "没有设置目标。";

    // What a new user starts with.
    main_page: "Main", "主頁", "主页";
    this_pc: "This PC", "本機", "此电脑";
    downloads: "Downloads", "下載", "下载";
    recycle_bin: "Recycle Bin", "資源回收筒", "回收站";
    notepad: "Notepad", "記事本", "记事本";
    calculator: "Calculator", "小算盤", "计算器";
    windows_settings: "Windows Settings", "Windows 設定", "Windows 设置";

    // The settings window.
    general: "General", "一般", "常规";
    triggers: "Opening", "呼叫方式", "呼出";
    look: "Appearance", "外觀", "外观";
    pages: "Pages", "頁面", "页面";
    about: "About", "關於", "关于";

    language: "Language", "語言", "语言";
    theme: "Theme", "佈景主題", "主题";
    as_windows: "As Windows", "跟隨系統", "跟随系统";
    light: "Light", "淺色", "浅色";
    dark: "Dark", "深色", "深色";
    startup: "Start with Windows", "開機時啟動", "开机启动";
    hide_after_launch: "Hide after opening an item", "開啟項目後隱藏", "打开项目后隐藏";
    hide_after_launch_note:
        "Hold Ctrl while clicking to keep it open once.",
        "按住 Ctrl 點選，可以這一次不隱藏。",
        "按住 Ctrl 点击，可以这一次不隐藏。";
    hide_on_leave: "Hide when the pointer leaves", "滑鼠離開後隱藏", "鼠标离开后隐藏";
    hide_on_leave_note:
        "When it was called with the mouse. Click the pin to keep it open.",
        "僅限用滑鼠呼叫出來時。點一下圖釘可以保持顯示。",
        "只在用鼠标呼出时生效。点一下图钉可以保持显示。";
    claunch_import: "Take over from CLaunch", "從 CLaunch 匯入", "从 CLaunch 导入";
    claunch_import_note:
        "Replaces the pages, layout and hotkeys here. CLaunch itself is not changed.",
        "會取代這裡的頁面、版面和快速鍵，不會更動 CLaunch。",
        "会替换这里的页面、布局和热键，不会改动 CLaunch。";
    import: "Import…", "匯入…", "导入…";
    import_ask: "Replace what is here?", "要取代現有內容嗎？", "要替换现有内容吗？";
    import_text:
        "{} items were found in CLaunch. The present config is kept as config.bak.toml.",
        "在 CLaunch 裡找到 {} 個項目。目前的設定會保留為 config.bak.toml。",
        "在 CLaunch 里找到 {} 个项目。现有配置会保留为 config.bak.toml。";
    import_skipped: "Left out: {}", "略過：{}", "跳过：{}";
    replace: "Replace", "取代", "替换";
    cancel: "Cancel", "取消", "取消";
    config_folder: "Config folder", "設定檔資料夾", "配置文件夹";
    open_folder: "Open", "開啟", "打开";
    icons: "Icons", "圖示", "图标";
    icons_note:
        "Fetch them again after a program changed its icon.",
        "程式換了圖示後，可以重新取得。",
        "程序换了图标后，可以重新获取。";
    refresh: "Refresh", "重新整理", "刷新";

    hotkey: "Hotkey", "快速鍵", "热键";
    hotkey_note: "Shows and hides the launcher from anywhere.", "在任何地方顯示或隱藏。", "在任何地方显示或隐藏。";
    press_keys: "Press the keys…", "請按下按鍵…", "请按下按键…";
    none: "None", "無", "无";
    clear: "Clear", "清除", "清除";
    needs_modifier: "Add Ctrl, Alt or Win", "需要搭配 Ctrl、Alt 或 Win", "需要搭配 Ctrl、Alt 或 Win";
    taken: "Taken by another program", "已被其他程式佔用", "已被其他程序占用";
    in_use: "Already used by {}", "已用於 {}", "已用于 {}";
    launcher: "the launcher", "呼叫啟動器", "呼出启动器";
    desktop: "Double-click the desktop", "按兩下桌面", "双击桌面";
    desktop_note: "On an empty spot.", "在桌面的空白處。", "在桌面的空白处。";
    corner: "Corner of the screen", "螢幕角落", "屏幕角落";
    corner_note: "Push the pointer into it.", "把滑鼠推到這個角落。", "把鼠标推到这个角。";
    corner_button: "Only with a mouse button held", "僅在按住滑鼠鍵時", "仅在按住鼠标键时";
    corner_button_note:
        "Such as when dragging a file there.",
        "例如拖著檔案過去時。",
        "例如拖着文件过去时。";
    off: "Off", "關", "关";
    top_left: "Top left", "左上", "左上";
    top_right: "Top right", "右上", "右上";
    bottom_left: "Bottom left", "左下", "左下";
    bottom_right: "Bottom right", "右下", "右下";

    columns: "Columns", "欄數", "列数";
    columns_note:
        "You can also drag the edges of the window. Icons stay where you put them.",
        "也可以直接拖曳視窗邊緣。圖示會留在原來的位置。",
        "也可以直接拖动窗口边缘。图标会留在原来的位置。";
    rows: "Rows", "列數", "行数";
    icon_size: "Icon size", "圖示大小", "图标大小";
    icon_size_note:
        "Or turn the wheel over the launcher while holding Ctrl.",
        "也可以在啟動器上按住 Ctrl 轉動滾輪。",
        "也可以在启动器上按住 Ctrl 滚动滚轮。";
    gap: "Spacing", "間距", "间距";
    show_names: "Names under the icons", "在圖示下方顯示名稱", "在图标下显示名称";
    transparency: "Transparency", "透明度", "透明度";
    glass: "Glass", "玻璃", "玻璃";
    glass_note:
        "What is behind shows through, blurred.",
        "後面的畫面模糊地透出來。",
        "后面的画面模糊地透出来。";
    motion: "Light and growing icons", "指標光與圖示放大", "指针光和图标放大";
    motion_note:
        "Light follows the pointer, and the icon under it grows.",
        "光跟著指標移動，指到的圖示會放大。",
        "光跟着指针移动，指到的图标会放大。";
    name_size: "Text size", "文字大小", "文字大小";
    font: "Font", "字型", "字体";
    font_note: "Empty: the font of Windows.", "留空則使用系統字型。", "留空则使用系统字体。";

    page_name: "Page name", "頁面名稱", "页面名称";
    items: "{} items", "{} 個項目", "{} 个项目";
    move_up: "Move up", "上移", "上移";
    move_down: "Move down", "下移", "下移";
    delete: "Delete", "刪除", "删除";
    delete_page_ask: "Delete the page “{}”?", "要刪除頁面「{}」嗎？", "要删除页面“{}”吗？";
    delete_page_text: "Its {} items go with it.", "其中的 {} 個項目會一起刪除。", "其中的 {} 个项目会一起删除。";

    tagline:
        "A small, steady icon launcher for Windows",
        "小巧穩定的 Windows 圖示啟動器",
        "小巧稳定的 Windows 图标启动器";
    check_updates: "Check for updates", "檢查更新", "检查更新";
    checking: "Checking…", "正在檢查…", "正在检查…";
    up_to_date: "This is the newest version.", "已是最新版本。", "已是最新版本。";
    update_found: "Version {} is available.", "有新版本 {}。", "有新版本 {}。";
    update_failed: "Could not check: {}", "檢查失敗：{}", "检查失败：{}";
    open_page: "Open the download page", "開啟下載頁面", "打开下载页面";
    website: "Website", "專案網頁", "项目主页";

    // The properties of an item.
    new_item_title: "New item", "新增項目", "新建项目";
    edit_title: "Properties", "內容", "属性";
    name: "Name", "名稱", "名称";
    target: "Target", "目標", "目标";
    target_hint: "A program, file, folder or web address", "程式、檔案、資料夾或網址", "程序、文件、文件夹或网址";
    file: "File…", "檔案…", "文件…";
    folder: "Folder…", "資料夾…", "文件夹…";
    arguments: "Arguments", "參數", "参数";
    arguments_hint: "%NAME% and <clipboard> are filled in", "可用 %NAME% 和 <clipboard>", "可用 %NAME% 和 <clipboard>";
    start_in: "Start in", "起始位置", "起始位置";
    start_in_hint: "The folder of the target", "目標所在的資料夾", "目标所在的文件夹";
    icon: "Icon", "圖示", "图标";
    icon_hint: "The target's own", "目標本身的圖示", "目标自己的图标";
    choose: "Choose…", "選擇…", "选择…";
    item_hotkey_hint: "Opens it from anywhere", "在任何地方都能開啟", "在任何地方都能打开";
    window: "Window", "視窗", "窗口";
    normal: "Normal", "一般", "普通";
    maximized: "Maximized", "最大化", "最大化";
    minimized: "Minimized", "最小化", "最小化";
    admin: "Run as administrator", "以系統管理員身分執行", "以管理员身份运行";
    switch_to: "If running, switch to its window", "已在執行時切換到其視窗", "已在运行时切换到它的窗口";
    save: "Save", "儲存", "保存";
    programs: "Programs and files", "程式和檔案", "程序和文件";
    icon_files: "Icons", "圖示", "图标";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales() {
        use Language::*;
        for (locale, language) in [
            ("zh-CN", SimplifiedChinese),
            ("zh-Hans-SG", SimplifiedChinese),
            ("zh_TW", TraditionalChinese),
            ("zh-Hant-HK", TraditionalChinese),
            ("en-US", English),
            ("ja-JP", English),
        ] {
            assert_eq!(Language::from_locale(locale), language, "{locale}");
        }
    }

    #[test]
    fn placeholders_are_the_same_in_every_language() {
        for (name, [en, tw, cn]) in NAMES {
            let count = |text: &str| text.matches("{}").count();
            assert!(!en.is_empty() && count(en) == count(tw) && count(en) == count(cn), "{name}");
        }
        assert_eq!(fill("{} and {}", &["a", "b{}"]), "a and b{}");
        assert_eq!(fill("{} and {}", &["a"]), "a and {}");
    }
}
