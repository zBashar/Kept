//! What Kept says, in English and in Arabic. English is in the code, the Arabic for it is here.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static ARABIC_ON: AtomicBool = AtomicBool::new(false);

/// "en", "ar", or anything else for the language of Windows.
pub fn choose(language: &str) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    let arabic = match language {
        "ar" => true,
        "en" => false,
        _ => (unsafe { GetUserDefaultUILanguage() } & 0x3FF) == 1,
    };
    ARABIC_ON.store(arabic, Ordering::Relaxed);
}

/// Arabic is on: the words are Arabic and the window is laid out from right to left.
pub fn arabic() -> bool {
    ARABIC_ON.load(Ordering::Relaxed)
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| ARABIC.iter().copied().collect())
}

/// The same in the chosen language. What has no Arabic yet stays English.
pub fn tr(english: &'static str) -> &'static str {
    if arabic() { table().get(english).copied().unwrap_or(english) } else { english }
}

/// With every `{}` filled in, in order.
pub fn trf(english: &'static str, with: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = tr(english);
    for w in with {
        let Some((before, after)) = rest.split_once("{}") else { break };
        out += before;
        out += w;
        rest = after;
    }
    out + rest
}

const ARABIC: &[(&str, &str)] = &[
    // Toolbar and its tips
    ("New folder", "مجلد جديد"),
    ("New folder (Ctrl+Shift+N)", "مجلد جديد (Ctrl+Shift+N)"),
    ("Cut (Ctrl+X)", "قص (Ctrl+X)"),
    ("Copy (Ctrl+C)", "نسخ (Ctrl+C)"),
    ("Paste (Ctrl+V)", "لصق (Ctrl+V)"),
    ("Rename (F2)", "إعادة تسمية (F2)"),
    ("Move to the Recycle Bin (Delete)", "نقل إلى سلة المحذوفات (Delete)"),
    ("Sort", "ترتيب"),
    ("View", "عرض"),
    ("Tools", "الأدوات"),
    ("More", "المزيد"),
    ("Preview (Alt+P)", "المعاينة (Alt+P)"),
    ("Back (Alt+Left)", "رجوع (Alt+Left)"),
    ("Forward (Alt+Right)", "تقدّم (Alt+Right)"),
    ("Up one level (Alt+Up)", "إلى المجلد الأعلى (Alt+Up)"),
    ("Refresh (F5)", "تحديث (F5)"),
    ("New tab (Ctrl+T)", "تبويب جديد (Ctrl+T)"),
    ("Close tab (Ctrl+W)", "إغلاق التبويب (Ctrl+W)"),
    ("Clear (Esc)", "مسح (Esc)"),
    ("Details (Ctrl+Shift+6)", "تفاصيل (Ctrl+Shift+6)"),
    ("Large icons (Ctrl+Shift+2)", "أيقونات كبيرة (Ctrl+Shift+2)"),
    ("Search every disk (Ctrl+Shift+F)", "البحث في كل الأقراص (Ctrl+Shift+F)"),
    ("Search only below this folder", "البحث داخل هذا المجلد فقط"),
    ("Click to copy this colour", "انقر لنسخ هذا اللون"),
    ("Stop copying", "إيقاف"),
    ("Restart to update", "أعد التشغيل للتحديث"),
    // Columns and sorting
    ("Name", "الاسم"),
    ("Date modified", "تاريخ التعديل"),
    ("Modified", "تاريخ التعديل"),
    ("Type", "النوع"),
    ("Size", "الحجم"),
    ("Dimensions", "الأبعاد"),
    ("Colours", "الألوان"),
    ("Ascending", "تصاعدي"),
    ("Descending", "تنازلي"),
    // Places
    ("This PC", "هذا الحاسوب"),
    ("Desktop", "سطح المكتب"),
    ("Downloads", "التنزيلات"),
    ("Documents", "المستندات"),
    ("Pictures", "الصور"),
    ("Music", "الموسيقى"),
    ("Videos", "الفيديو"),
    ("Recycle Bin", "سلة المحذوفات"),
    ("Whole PC", "كل الحاسوب"),
    ("This folder", "هذا المجلد"),
    // Right-click and menus
    ("Open in new tab", "فتح في تبويب جديد"),
    ("Open in new window", "فتح في نافذة جديدة"),
    ("Pin to sidebar", "تثبيت في الشريط الجانبي"),
    ("Unpin from sidebar", "إلغاء التثبيت من الشريط الجانبي"),
    ("Folder colour", "لون المجلد"),
    ("As Windows", "كما في Windows"),
    ("Another colour\u{2026}", "لون آخر\u{2026}"),
    ("Convert to", "تحويل إلى"),
    ("PDF, one page for each", "PDF، صفحة لكل صورة"),
    ("Pack into", "ضغط إلى"),
    ("Unpack into a folder", "فك الضغط إلى مجلد"),
    ("Unpack each into a folder", "فك ضغط كل ملف إلى مجلد"),
    ("Tags", "الوسوم"),
    ("No tags", "بلا وسوم"),
    ("Show in its folder", "إظهار في مجلده"),
    ("Find files that are here twice", "البحث عن الملفات المكررة هنا"),
    ("Paste", "لصق"),
    ("Undo", "تراجع"),
    ("Open in File Explorer", "فتح في مستكشف الملفات"),
    ("Open in Terminal", "فتح في الطرفية"),
    ("Two windows side by side", "نافذتان متجاورتان"),
    ("A ZIP can only be looked into and copied from. To change what is in it, unpack it first.", "ملف ZIP يُفتح للاطلاع والنسخ منه فقط. لتغيير محتواه فكّ ضغطه أولًا."),
    ("Copied {} out of the ZIP. Paste it where you want it.", "نُسخ {} من ملف ZIP. الصقه حيث تريد."),
    ("Stopped", "أُوقف"),
    ("Open", "فتح"),
    ("Columns", "أعمدة"),
    ("{} selected files", "{} ملفات محددة"),
    ("Kept's own Start menu, on the Windows key", "قائمة ابدأ الخاصة بـ Kept، على مفتاح Windows"),
    ("The Windows key now opens Kept's Start menu. The same line in this menu turns it off again.", "مفتاح Windows يفتح الآن قائمة ابدأ الخاصة بـ Kept. السطر نفسه في هذه القائمة يوقفها."),
    ("The Windows key opens the Start menu of Windows again.", "مفتاح Windows يفتح قائمة ابدأ الخاصة بـ Windows من جديد."),
    ("That did not work, so nothing is different.", "لم ينجح ذلك، فلم يتغير شيء."),
    ("Type to find a program", "اكتب للبحث عن برنامج"),
    ("Reading the programs\u{2026}", "جارٍ قراءة البرامج\u{2026}"),
    ("No program is called that", "لا يوجد برنامج بهذا الاسم"),
    ("Press again", "اضغط مرة أخرى"),
    ("Esc closes", "مفتاح Esc يغلق"),
    ("Lock", "قفل"),
    ("Sleep", "سكون"),
    ("Restart", "إعادة التشغيل"),
    ("Shut down", "إيقاف التشغيل"),
    ("Downloading", "جارٍ التنزيل"),
    ("Downloaded {}", "تم تنزيل {}"),
    ("Stopped, nothing was downloaded", "أُوقف، ولم يُنزَّل شيء"),
    ("Could not download: {}", "تعذّر التنزيل: {}"),
    ("Download the copied link here", "تنزيل الرابط المنسوخ هنا"),
    ("Open a folder first: what the phone sends lands in it.", "افتح مجلدًا أولًا: ما يرسله الهاتف يُحفظ فيه."),
    ("Receive from a phone", "استلام من هاتف"),
    ("Send to a phone: {}", "إرسال إلى هاتف: {}"),
    ("Receive from a phone\u{2026}", "استلام من هاتف\u{2026}"),
    ("Send to a phone\u{2026}", "إرسال إلى هاتف\u{2026}"),
    ("Scan this with the phone's camera", "امسح هذا الرمز بكاميرا الهاتف"),
    ("The phone and this PC must be on the same Wi-Fi.", "يجب أن يكون الهاتف وهذا الحاسوب على شبكة Wi-Fi نفسها."),
    ("Taken by the phone: {}   Arrived here: {}", "أخذ الهاتف: {}   وصل إلى هنا: {}"),
    ("What the phone sends lands in {}", "ما يرسله الهاتف يُحفظ في {}"),
    ("Esc closes this and ends the sharing", "مفتاح Esc يغلق هذه البطاقة وينهي المشاركة"),
    ("Your own shortcuts\u{2026}", "اختصاراتك الخاصة\u{2026}"),
    ("{} is not there", "{} غير موجود"),
    ("Copy", "نسخ"),
    ("Hidden files", "الملفات المخفية"),
    ("Folder sizes", "أحجام المجلدات"),
    ("File name extensions", "امتدادات أسماء الملفات"),
    ("Keep a list of this PC for instant search", "الاحتفاظ بقائمة لهذا الحاسوب للبحث الفوري"),
    ("Use Kept in place of File Explorer", "استخدام Kept بدلًا من مستكشف الملفات"),
    ("Look for updates", "البحث عن تحديثات"),
    ("Test versions", "النسخ التجريبية"),
    ("Look", "المظهر"),
    ("Language", "اللغة"),
    ("Windows style", "نمط Windows"),
    ("Mac style", "نمط Mac"),
    ("Light or dark as Windows", "فاتح أو داكن كما في Windows"),
    ("Always light", "فاتح دائمًا"),
    ("Always dark", "داكن دائمًا"),
    ("Accent colour", "لون التمييز"),
    ("As the colours say", "حسب مجموعة الألوان"),
    ("Font", "الخط"),
    ("Another font\u{2026}", "خط آخر\u{2026}"),
    ("Text size", "حجم النص"),
    ("Spacing", "التباعد"),
    ("Small", "صغير"),
    ("Normal", "عادي"),
    ("Large", "كبير"),
    ("Larger", "أكبر"),
    ("Largest", "الأكبر"),
    ("Tight", "متقارب"),
    ("Roomy", "متباعد"),
    // Colours
    ("Red", "أحمر"),
    ("Orange", "برتقالي"),
    ("Yellow", "أصفر"),
    ("Green", "أخضر"),
    ("Blue", "أزرق"),
    ("Purple", "بنفسجي"),
    ("Grey", "رمادي"),
    ("Pink", "وردي"),
    ("Teal", "أزرق مخضر"),
    ("Black", "أسود"),
    // What the window says
    ("This folder is empty", "هذا المجلد فارغ"),
    ("Nothing found", "لم يُعثر على شيء"),
    ("Opening", "جارٍ الفتح"),
    ("Select a file to see it here", "اختر ملفًا لتراه هنا"),
    ("Select a picture to see what the tools can do with it", "اختر صورة لترى ما تستطيع الأدوات فعله بها"),
    ("Search this PC", "ابحث في هذا الحاسوب"),
    ("Search {}", "ابحث في {}"),
    ("Search: {}", "بحث: {}"),
    ("{} free of {}", "{} متاحة من {}"),
    ("{} selected", "المحدد: {}"),
    ("{} items", "العناصر: {}"),
    ("1 item", "عنصر واحد"),
    ("Still reading your disks, {} names so far", "ما زالت قراءة الأقراص جارية، {} اسم حتى الآن"),
    ("Reading the names of all files. They stay on this PC.", "تُقرأ أسماء كل الملفات، وتبقى على هذا الحاسوب."),
    ("The list is gone. Searching the whole PC now takes longer.", "حُذفت القائمة. البحث في كل الحاسوب سيستغرق الآن وقتًا أطول."),
    ("Can't find \"{}\"", "تعذّر العثور على \"{}\""),
    ("{} copied", "نُسخ {}"),
    ("Path copied", "نُسخ المسار"),
    ("Copied. Press Ctrl+V on the page to put it in.", "تم النسخ. اضغط Ctrl+V في الصفحة لوضعه."),
    ("Version {} is ready", "النسخة {} جاهزة"),
    ("This is the newest version", "هذه أحدث نسخة"),
    ("A new version is ready. Your tabs come back.", "نسخة جديدة جاهزة. ستعود تبويباتك كما هي."),
    ("Couldn't reach the updates. Try again later.", "تعذّر الوصول إلى التحديثات. حاول لاحقًا."),
    ("The update was damaged on the way, so it was not used.", "وصل التحديث تالفًا، فلم يُستخدم."),
    ("Windows did not let the update replace Kept.exe in its folder.", "لم يسمح Windows للتحديث باستبدال Kept.exe في مجلده."),
    ("Open all {} items?", "هل تريد فتح كل العناصر وعددها {}؟"),
    ("Undone", "تم التراجع"),
    ("Nothing to undo", "لا شيء للتراجع عنه"),
    ("Not everything could be undone", "تعذّر التراجع عن كل شيء"),
    ("Files are still being copied. Try again when that is done.", "ما زال نسخ الملفات جاريًا. حاول بعد انتهائه."),
    ("The clipboard is in use by another program. Try again.", "الحافظة مستخدمة من برنامج آخر. حاول مرة أخرى."),
    ("The tool could not be started.", "تعذّر تشغيل الأداة."),
    ("Windows could not do that", "تعذّر على Windows تنفيذ ذلك"),
    ("Folders now open in Kept. The same line in this menu turns it off again.", "تُفتح المجلدات الآن في Kept. السطر نفسه في هذه القائمة يوقف ذلك."),
    ("Folders open in File Explorer again.", "عادت المجلدات تُفتح في مستكشف الملفات."),
    ("Windows did not allow that change, so nothing is different.", "لم يسمح Windows بهذا التغيير، فلم يتغير شيء."),
    ("This folder is no longer here.", "هذا المجلد لم يعد موجودًا."),
    ("You don't have permission to open this folder.", "ليس لديك إذن بفتح هذا المجلد."),
    ("There is no disk in this drive.", "لا يوجد قرص في هذا المشغّل."),
    ("The network folder can't be reached.", "تعذّر الوصول إلى مجلد الشبكة."),
    ("Extra large icons", "أيقونات كبيرة جدًا"),
    ("Large icons", "أيقونات كبيرة"),
    ("Medium icons", "أيقونات متوسطة"),
    ("Details", "تفاصيل"),
    ("Preview", "المعاينة"),
    ("Select all", "تحديد الكل"),
    ("Copy as path", "نسخ كمسار"),
    ("Copy this folder's path", "نسخ مسار هذا المجلد"),
    ("Searching\u{2026}", "جارٍ البحث\u{2026}"),
    ("Opening\u{2026}", "جارٍ الفتح\u{2026}"),
    ("Working\u{2026}", "جارٍ العمل\u{2026}"),
    ("The list of this PC is off, see More", "قائمة هذا الحاسوب متوقفة، انظر «المزيد»"),
    ("Snipt, Typt, Kashkool and others", "Snipt و Typt و Kashkool وغيرها"),
    ("A name can't contain  \\ / : * ? \" < > |", "لا يمكن أن يحتوي الاسم على  \\ / : * ? \" < > |"),
    // Jobs
    ("Copying", "جارٍ النسخ"),
    ("Packing", "جارٍ الضغط"),
    ("Saving the sound", "جارٍ حفظ الصوت"),
    ("Save the sound as M4A", "حفظ الصوت بصيغة M4A"),
    ("Made {} sound files", "أُنشئت {} ملفات صوتية"),
    ("Windows could not read the sound of {}", "تعذّر على Windows قراءة الصوت في {}"),
    ("Windows could not read the sound of {} files", "تعذّر على Windows قراءة الصوت في {} ملفات"),
    ("Unpacking", "جارٍ فك الضغط"),
    ("{}, {} of {}", "{}، {} من {}"),
    ("Made {}", "أُنشئ {}"),
    ("Made {} pictures", "أُنشئت {} صورة"),
    ("{} could not be read as a picture", "تعذّرت قراءة {} كصورة"),
    ("{} files could not be read as pictures", "تعذّرت قراءة {} ملفات كصور"),
    ("Stopped, nothing was made", "أُوقف، ولم يُنشأ شيء"),
    ("Stopped, nothing was unpacked", "أُوقف، ولم يُفك ضغط شيء"),
    ("Could not pack: {}", "تعذّر الضغط: {}"),
    ("Unpacked into {}", "فُك الضغط إلى {}"),
    ("Unpacked {} files", "فُك ضغط {} ملفات"),
    ("Moved to the Recycle Bin: {}. Ctrl+Z brings it back.", "نُقل إلى سلة المحذوفات: {}. اضغط Ctrl+Z للاستعادة."),
    // The clipboard history
    ("Search what you copied", "ابحث في ما نسخته"),
    ("All", "الكل"),
    ("Pinned", "المثبّتة"),
    ("Text", "نص"),
    ("Files", "ملفات"),
    ("File", "ملف"),
    ("{} files", "{} ملفات"),
    ("now", "الآن"),
    ("{} min", "{} د"),
    ("{} h", "{} س"),
    ("{} d", "{} ي"),
    ("Nothing copied yet. What you copy from now on shows here.", "لم يُنسخ شيء بعد. ما تنسخه من الآن يظهر هنا."),
    ("Nothing here fits", "لا شيء هنا يطابق"),
    ("Clear all", "مسح الكل"),
    ("Enter pastes  \u{00B7}  Ctrl+P pins  \u{00B7}  Del removes", "Enter للّصق  \u{00B7}  Ctrl+P للتثبيت  \u{00B7}  Del للحذف"),
];
