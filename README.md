<div align="center">

<img src="docs/logo.png" width="110" alt="Port Cleaner logo">

# Port Cleaner

**نظّف بقايا ومخلفات launchers لعبة GTA VI بأمان، وملفات الحفظ في أمان**<br>
**Safely sweep away GTA VI launcher leftovers: caches, pipelines and logs, with your saves kept safe**

[![Release](https://img.shields.io/github/v/release/TechnoAfandi/Port-Cleaner?style=for-the-badge&color=cc2232)](https://github.com/TechnoAfandi/Port-Cleaner/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/TechnoAfandi/Port-Cleaner/total?style=for-the-badge&color=ffd81f)](https://github.com/TechnoAfandi/Port-Cleaner/releases)
[![Rust](https://img.shields.io/badge/Rust-egui-b7410e?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/github/license/TechnoAfandi/Port-Cleaner?style=for-the-badge&color=22c55e)](LICENSE)

[**⬇️ تحميل / Download**](https://github.com/TechnoAfandi/Port-Cleaner/releases/latest) · [العربية](#العربية) · [English](#english)

<img src="docs/screenshot.png" alt="Port Cleaner" width="820">

</div>

---

<div dir="rtl">

## العربية

كل launcher جديد لـ GTA VI بيسيب وراه كاش وملفات shaders وسجلات وإعدادات، وأحيانًا جيجات كاملة. **Port Cleaner** يبحث في القرص الذي تختاره، ويعرض لك كل launcher لقاه وحجمه مقسّمًا، وأنت تقرر ماذا تمسح.

### 🗂️ التصنيفات

| اللون | النوع | |
|---|---|---|
| 🟢 | ملفات الحفظ | تُنسخ احتياطيًا قبل أي حذف كامل |
| 🔵 | الإعدادات | |
| 🟠 | الكاش وshader pipelines والسجلات | آمن تمامًا للحذف |
| ⚪ | ملفات البرنامج | |
| 🟣 | ملفات اللعبة | **محمية**، لا تُحذف أبدًا |

### 🧹 أوضاع التنظيف لكل launcher

- **إبقاء:** لا يلمسه.
- **حذف الكاش فقط:** يحتفظ بالحفظ والإعدادات.
- **حذف كل شيء ما عدا الحفظ.**
- **حذف كل شيء:** مع نسخة احتياطية تلقائية للحفظ، وملفات اللعبة لا تُمس.

ويمكنك إرسال الملفات إلى **سلة المحذوفات** بدل الحذف النهائي.

### 📥 التحميل والتشغيل

1. حمّل **`PortCleaner-x.x.x.exe`** من صفحة [**الإصدارات (Releases)**](https://github.com/TechnoAfandi/Port-Cleaner/releases/latest).
2. شغّله، واختر القرص أو المجلد، واضغط **SCAN**. فعّل **Deep scan** للبحث في كل القرص.

> [!NOTE]
> البرنامج غير موقّع رقميًا، فممكن تظهر لك رسالة Windows SmartScreen. اضغط **More info** ثم **Run anyway**.

</div>

---

## English

Every new GTA VI launcher leaves caches, shader pipelines, logs and settings behind, sometimes gigabytes of them. **Port Cleaner** scans the drive or folder you pick, lists every launcher it finds with its size broken down, and lets you decide what goes.

### 🗂️ Categories

| Color | Kind | |
|---|---|---|
| 🟢 | Saves | backed up before any full delete |
| 🔵 | Settings | |
| 🟠 | Cache, shader pipelines and logs | always safe to delete |
| ⚪ | Program files | |
| 🟣 | Game files | **protected**, never deleted |

### 🧹 Clean modes, per launcher

- **Keep:** leave it alone.
- **Delete cache only:** keep saves and settings.
- **Delete all but saves.**
- **Delete everything:** saves are backed up first, and game files are never touched.

You can also send files to the **Recycle Bin** instead of deleting them permanently.

### 📥 Download & run

1. Download **`PortCleaner-x.x.x.exe`** from the [**Releases**](https://github.com/TechnoAfandi/Port-Cleaner/releases/latest) page.
2. Run it, pick a drive or folder and click **SCAN**. Turn on **Deep scan** to search the whole drive.

> [!NOTE]
> The app isn't code-signed, so Windows SmartScreen may warn you. Click **More info**, then **Run anyway**.

### 🛠️ Build from source

You need [Rust](https://rustup.rs/) (stable).

```powershell
cargo test
cargo build --release   # target\release\port-cleaner.exe
```

A small native app (egui), about 5 MB, with no runtime to install.

Port Cleaner is a fan-made tool, not affiliated with or endorsed by Rockstar Games or Take-Two Interactive.

---

<div align="center">

Made by **[Techno Afandi](https://technoafandi.com/)** · [All projects](https://github.technoafandi.com/) · MIT License

</div>
