<div align="center">

<img src="assets/icon.svg" alt="" width="96">

# claunch1ms

**小巧、穩定的 Windows 圖示啟動器。**<br>
按一個鍵，點一個圖示。CLaunch 的替代品，原本的頁面可以直接匯入。

[![CI](https://github.com/Ray7Hwang/claunch1ms/actions/workflows/ci.yml/badge.svg)](https://github.com/Ray7Hwang/claunch1ms/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Ray7Hwang/claunch1ms)](https://github.com/Ray7Hwang/claunch1ms/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) | 繁體中文 | [简体中文](README.zh-CN.md)

</div>

按 <kbd>Alt</kbd>+<kbd>Q</kbd>，或是按兩下桌面，程式、資料夾和網址就在眼前，每個都在你放的位置。
點一下，或是輸入名稱裡的一兩個字母，開啟之後啟動器會自動收起。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/launcher-dark-zh-TW.png">
  <img src="docs/images/launcher-light-zh-TW.png" alt="啟動器：分頁的圖示方格" width="500">
</picture>

## 為什麼用 claunch1ms

- **按下就出現。** 從按鍵到視窗顯示約 20 毫秒，大部分用來取毛玻璃後面的畫面。
- **不會消失。** 萬一當掉或沒有回應，有一個很小的看護程式會重新啟動它。
- **感覺不到它。** 沒有操作時測不出 CPU 用量，移動滑鼠時不到一個核心的 1%；連同看護程式占 10–16 MB 私有記憶體。設定視窗是獨立的
  程式，關掉就不占任何資源。
- **不打擾、不蒐集。** 沒有帳號，沒有遙測，不會在背景更新。只有按下「檢查更新」時才會連線。
  毛玻璃用到的螢幕畫面只在啟動器顯示時留在記憶體裡，從不儲存。
- **只有一個檔案。** 不用安裝。用 Rust 撰寫，介面用 [Slint](https://slint.dev)，只靠 CPU 繪製。

## 開始使用

1. 從[最新版本](https://github.com/Ray7Hwang/claunch1ms/releases/latest)下載 `claunch1ms.exe`，
   放到一個固定的位置，例如 `D:\Tools\claunch1ms`。
2. 執行它。如果你在用 CLaunch，它的頁面會自動匯入；沒有的話，會先放幾個常用圖示。
3. 把程式、檔案、資料夾或網址拖進視窗。
4. 在設定裡開啟「開機時啟動」。

這個檔案沒有數位簽章，Windows SmartScreen 可能會提醒：點「其他資訊」，再點「仍要執行」。
發行頁面上有它的 SHA-256 檢查碼。

需要 64 位元的 Windows 10 或 11。更新時，先從通知區域的選單結束 claunch1ms，再取代檔案。不想用了，
就關掉「開機時啟動」，結束程式，然後刪除這個檔案和它的設定檔資料夾。

## 從 CLaunch 換過來

第一次啟動會讀取 CLaunch 4 的設定，匯入頁面、項目（包括參數和圖示）、方格版面和快速鍵。
CLaunch 自己的檔案只讀取，不更動。之後也可以隨時在「設定 → 一般 → 從 CLaunch 匯入」重新匯入。

正式換過來之前，先結束 CLaunch：兩個程式不能同時用同一個快速鍵。

刻意不做的：子選單、面板、外掛，以及 CLaunch 內建的功能（例如暫停螢幕保護程式）。
匯入時會告訴你哪些項目沒能匯入。

## 怎麼用

| 操作 | 作用 |
|---|---|
| <kbd>Alt</kbd>+<kbd>Q</kbd>、按兩下桌面，或把滑鼠推到螢幕角落 | 叫出啟動器（每一種都可以改或關掉） |
| 點放大鏡，或直接輸入 | 搜尋所有頁面；中文名稱也可以用漢語拼音的全拼或首字母 |
| 方向鍵、<kbd>Enter</kbd> | 選擇並開啟 |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 或 <kbd>Ctrl</kbd>+點選 | 開啟，啟動器不收起 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | 以系統管理員身分開啟 |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd>、<kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>9</kbd>、在分頁標籤上捲動滾輪 | 換頁 |
| 拖曳視窗邊緣 | 調整視窗大小；圖示都留在原來的位置，放不下的用滾輪就能看到（<kbd>Shift</kbd>+滾輪左右捲動） |
| 按兩下視窗邊緣 | 讓視窗剛好放下所有圖示 |
| <kbd>Ctrl</kbd>+滾輪 | 放大或縮小圖示 |
| 拖曳圖示 | 移動，也可以移到別的頁面 |
| 把檔案拖到程式上 | 用這個程式開啟，或是新增到這裡 |
| <kbd>Alt</kbd>+<kbd>Enter</kbd>、<kbd>Delete</kbd> | 內容、移除 |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | 復原 |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | 設定 |
| <kbd>Esc</kbd> | 結束搜尋，再按一次收起 |

每個項目還可以有自己的快速鍵、以系統管理員身分執行，或是在程式已經開啟時直接切換到它的視窗。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/settings-dark-zh-TW.png">
  <img src="docs/images/settings-light-zh-TW.png" alt="設定視窗" width="783">
</picture>

## 設定檔

所有內容都在 `config.toml` 裡：放在程式旁邊的 `config` 資料夾；如果程式所在的資料夾不能寫入，就放在
`%APPDATA%\claunch1ms`。claunch1ms 執行時也可以直接修改，儲存後立即生效。如果寫錯了，claunch1ms
會繼續使用上一個正確的版本，並把出錯的行號寫進 `claunch1ms.log`。

`config.bak.toml` 是上一次修改之前的版本，`backup` 裡保留最近 15 個有修改的日子，每天一份。

每一項的寫法和預設值見[英文說明裡的範例](README.md#the-config-file)。

## 自己編譯

需要 [Rust 工具鏈](https://rustup.rs)和 Visual Studio Build Tools：

```sh
git clone https://github.com/Ray7Hwang/claunch1ms
cd claunch1ms
cargo build --release    # target/release/claunch1ms.exe
```

[ARCHITECTURE.md](docs/ARCHITECTURE.md) 說明運作方式，
[CONTRIBUTING.md](CONTRIBUTING.md) 說明如何參與，
[SECURITY.md](SECURITY.md) 說明如何回報安全問題（以上為英文）。

## 授權

[MIT](LICENSE)。介面使用 Slint，依照其
[Royalty-free License 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md) 授權。
程式用到的其他開源函式庫的授權條款，見每個版本附帶的 `THIRD-PARTY-LICENSES.txt`。

claunch1ms 是獨立專案，與 CLaunch 及其作者沒有關聯，也沒有得到他們的認可。
這裡提到 CLaunch，只是為了說明 claunch1ms 能匯入什麼。
