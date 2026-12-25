// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! What the lock screen tile says, in the languages NectarLink speaks. LogonUI
//! can't read the app's translation files, so the few strings live here.

/// One of the tile's messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    /// The tile's title.
    Title,
    /// Under the title, before anything happens.
    Hint,
    /// The button.
    Unlock,
    /// The phone's owner said no, or didn't answer in time.
    Declined,
    /// This user isn't set up (or must set it up again).
    NotEnrolled,
    /// The phone isn't connected.
    PhoneAway,
    /// Too many failed tries.
    LockedOut,
    /// NectarLink isn't running in this session.
    NotRunning,
    /// Windows refused the password it got.
    Rejected,
    /// Anything else.
    Failed,
    /// Nobody has typed the password since a restart (or since NectarLink started).
    PasswordFirst,
    /// NectarLink stayed busy with another request.
    Busy,
    /// NectarLink runs as another account than the one signed in.
    OtherAccount,
    /// Something other than the installed NectarLink answered.
    OtherProgram,
}

/// `text` in `language`, the language ID Windows reports.
pub fn get(text: Text, language: u16) -> &'static str {
    let i = text as usize;
    // Without the region, but for Chinese, whose regions use different
    // characters: Taiwan, Hong Kong and Macao the traditional ones.
    let table: &[&str; 14] = match (language & 0x3ff, language) {
        (0x04, 0x0404 | 0x0c04 | 0x1404) => &ZH_TW,
        (0x01, _) => &AR,
        (0x04, _) => &ZH,
        (0x07, _) => &DE,
        (0x0a, _) => &ES,
        (0x0c, _) => &FR,
        (0x11, _) => &JA,
        (0x12, _) => &KO,
        (0x15, _) => &PL,
        (0x16, _) => &PT,
        (0x19, _) => &RU,
        (0x1f, _) => &TR,
        (0x21, _) => &ID,
        (0x22, _) => &UK,
        (0x29, _) => &FA,
        (0x2a, _) => &VI,
        _ => &EN,
    };
    table[i]
}

const EN: [&str; 14] = [
    "Unlock with phone",
    "Confirm on your phone.",
    "Unlock",
    "Not confirmed on the phone.",
    "This account isn't set up to unlock with a phone. Turn it on in NectarLink on this PC.",
    "Your phone isn't connected. Bring it close, on the same network.",
    "Too many tries. Use your password, or try again later.",
    "NectarLink isn't running for this account.",
    "Windows didn't accept the password. If you changed it, set up unlocking again in NectarLink.",
    "Couldn't unlock with the phone. Use your password.",
    "After a restart, use your password once. Then you can unlock with your phone.",
    "NectarLink is busy with another request. Try again in a moment.",
    "NectarLink is running under another account. Start it normally, not as administrator, and try again.",
    "Something other than the installed NectarLink answered. Use your password, then restart NectarLink.",
];
const DE: [&str; 14] = [
    "Mit Telefon entsperren",
    "Bestätige es am Telefon.",
    "Entsperren",
    "Am Telefon nicht bestätigt.",
    "Dieses Konto ist nicht zum Entsperren mit dem Telefon eingerichtet. Schalte es in NectarLink auf diesem PC ein.",
    "Dein Telefon ist nicht verbunden. Bring es in die Nähe, im selben Netzwerk.",
    "Zu viele Versuche. Nutze dein Kennwort oder versuche es später.",
    "NectarLink läuft für dieses Konto nicht.",
    "Windows hat das Kennwort nicht angenommen. Wenn du es geändert hast, richte das Entsperren in NectarLink neu ein.",
    "Entsperren mit dem Telefon hat nicht geklappt. Nutze dein Kennwort.",
    "Nach einem Neustart einmal das Kennwort nutzen. Danach geht das Entsperren mit dem Telefon.",
    "NectarLink ist gerade mit einer anderen Anfrage beschäftigt. Versuche es gleich noch einmal.",
    "NectarLink läuft unter einem anderen Konto. Starte es normal, nicht als Administrator, und versuche es noch einmal.",
    "Statt des installierten NectarLink hat etwas anderes geantwortet. Nutze dein Kennwort und starte NectarLink dann neu.",
];
const ES: [&str; 14] = [
    "Desbloquear con el teléfono",
    "Confirma en el teléfono.",
    "Desbloquear",
    "No se confirmó en el teléfono.",
    "Esta cuenta no está configurada para desbloquearse con el teléfono. Actívalo en NectarLink en este PC.",
    "Tu teléfono no está conectado. Acércalo, en la misma red.",
    "Demasiados intentos. Usa tu contraseña o inténtalo más tarde.",
    "NectarLink no se está ejecutando para esta cuenta.",
    "Windows no aceptó la contraseña. Si la cambiaste, vuelve a configurar el desbloqueo en NectarLink.",
    "No se pudo desbloquear con el teléfono. Usa tu contraseña.",
    "Tras reiniciar, usa tu contraseña una vez. Después podrás desbloquear con el teléfono.",
    "NectarLink está ocupado con otra solicitud. Inténtalo de nuevo en un momento.",
    "NectarLink se está ejecutando con otra cuenta. Ábrelo de forma normal, no como administrador, y vuelve a intentarlo.",
    "Respondió algo distinto del NectarLink instalado. Usa tu contraseña y después reinicia NectarLink.",
];
const JA: [&str; 14] = [
    "スマートフォンでロック解除",
    "スマートフォンで確認してください。",
    "ロック解除",
    "スマートフォンで確認されませんでした。",
    "このアカウントはスマートフォンでのロック解除が設定されていません。この PC の NectarLink でオンにしてください。",
    "スマートフォンが接続されていません。同じネットワークで近くに置いてください。",
    "試行回数が多すぎます。パスワードを使うか、後でもう一度お試しください。",
    "このアカウントで NectarLink が実行されていません。",
    "Windows がパスワードを受け付けませんでした。変更した場合は NectarLink でロック解除を設定し直してください。",
    "スマートフォンでロック解除できませんでした。パスワードを使ってください。",
    "再起動後は一度パスワードを使ってください。その後はスマートフォンでロック解除できます。",
    "NectarLink は別の要求を処理中です。少ししてからもう一度お試しください。",
    "NectarLink が別のアカウントで実行されています。管理者としてではなく通常どおり起動して、もう一度お試しください。",
    "インストールされている NectarLink 以外のものが応答しました。パスワードを使ってから、NectarLink を再起動してください。",
];
const PL: [&str; 14] = [
    "Odblokuj telefonem",
    "Potwierdź na telefonie.",
    "Odblokuj",
    "Nie potwierdzono na telefonie.",
    "To konto nie ma włączonego odblokowywania telefonem. Włącz je w NectarLink na tym komputerze.",
    "Telefon nie jest połączony. Przybliż go, w tej samej sieci.",
    "Zbyt wiele prób. Użyj hasła albo spróbuj później.",
    "NectarLink nie działa dla tego konta.",
    "Windows nie przyjął hasła. Jeśli je zmieniłeś, skonfiguruj odblokowywanie w NectarLink od nowa.",
    "Nie udało się odblokować telefonem. Użyj hasła.",
    "Po ponownym uruchomieniu użyj raz hasła. Potem odblokujesz telefonem.",
    "NectarLink obsługuje teraz inne żądanie. Spróbuj ponownie za chwilę.",
    "NectarLink działa na innym koncie. Uruchom go normalnie, nie jako administrator, i spróbuj ponownie.",
    "Odpowiedział inny program niż zainstalowany NectarLink. Użyj hasła, a potem uruchom NectarLink ponownie.",
];
const PT: [&str; 14] = [
    "Desbloquear com o celular",
    "Confirme no celular.",
    "Desbloquear",
    "Não confirmado no celular.",
    "Esta conta não está configurada para desbloquear com o celular. Ative no NectarLink deste PC.",
    "Seu celular não está conectado. Deixe-o perto, na mesma rede.",
    "Tentativas demais. Use sua senha ou tente mais tarde.",
    "O NectarLink não está em execução para esta conta.",
    "O Windows não aceitou a senha. Se você a mudou, configure o desbloqueio de novo no NectarLink.",
    "Não foi possível desbloquear com o celular. Use sua senha.",
    "Depois de reiniciar, use sua senha uma vez. Depois disso, dá para desbloquear com o celular.",
    "O NectarLink está ocupado com outro pedido. Tente de novo em instantes.",
    "O NectarLink está em execução em outra conta. Abra-o normalmente, não como administrador, e tente de novo.",
    "Algo diferente do NectarLink instalado respondeu. Use sua senha e depois reinicie o NectarLink.",
];
const RU: [&str; 14] = [
    "Разблокировать телефоном",
    "Подтвердите на телефоне.",
    "Разблокировать",
    "Не подтверждено на телефоне.",
    "Для этой учётной записи не настроена разблокировка телефоном. Включите её в NectarLink на этом ПК.",
    "Телефон не подключён. Поднесите его ближе, в той же сети.",
    "Слишком много попыток. Используйте пароль или попробуйте позже.",
    "NectarLink не запущен для этой учётной записи.",
    "Windows не принял пароль. Если вы его меняли, настройте разблокировку в NectarLink заново.",
    "Не удалось разблокировать телефоном. Используйте пароль.",
    "После перезагрузки один раз войдите с паролем. Потом можно будет разблокировать телефоном.",
    "NectarLink занят другим запросом. Попробуйте ещё раз чуть позже.",
    "NectarLink запущен под другой учётной записью. Запустите его как обычно, не от имени администратора, и попробуйте снова.",
    "Ответил не установленный NectarLink, а другая программа. Используйте пароль, затем перезапустите NectarLink.",
];
const TR: [&str; 14] = [
    "Telefonla kilidi aç",
    "Telefonunda onayla.",
    "Kilidi aç",
    "Telefonda onaylanmadı.",
    "Bu hesap telefonla kilit açmaya ayarlı değil. Bu bilgisayardaki NectarLink'te aç.",
    "Telefonun bağlı değil. Aynı ağda yakına getir.",
    "Çok fazla deneme. Parolanı kullan ya da daha sonra dene.",
    "NectarLink bu hesap için çalışmıyor.",
    "Windows parolayı kabul etmedi. Değiştirdiysen NectarLink'te kilit açmayı yeniden ayarla.",
    "Telefonla kilit açılamadı. Parolanı kullan.",
    "Yeniden başlattıktan sonra bir kez parolanı kullan. Sonra telefonla kilidi açabilirsin.",
    "NectarLink başka bir istekle meşgul. Birazdan yeniden dene.",
    "NectarLink başka bir hesapla çalışıyor. Yönetici olarak değil, normal şekilde başlat ve yeniden dene.",
    "Yüklü NectarLink yerine başka bir şey yanıt verdi. Parolanı kullan, sonra NectarLink'i yeniden başlat.",
];
const VI: [&str; 14] = [
    "Mở khóa bằng điện thoại",
    "Xác nhận trên điện thoại.",
    "Mở khóa",
    "Chưa được xác nhận trên điện thoại.",
    "Tài khoản này chưa được thiết lập để mở khóa bằng điện thoại. Bật trong NectarLink trên PC này.",
    "Điện thoại chưa kết nối. Để gần, cùng mạng.",
    "Thử quá nhiều lần. Dùng mật khẩu hoặc thử lại sau.",
    "NectarLink không chạy cho tài khoản này.",
    "Windows không chấp nhận mật khẩu. Nếu bạn đã đổi, hãy thiết lập lại mở khóa trong NectarLink.",
    "Không mở khóa được bằng điện thoại. Hãy dùng mật khẩu.",
    "Sau khi khởi động lại, hãy dùng mật khẩu một lần. Sau đó bạn có thể mở khóa bằng điện thoại.",
    "NectarLink đang bận xử lý yêu cầu khác. Hãy thử lại sau giây lát.",
    "NectarLink đang chạy dưới tài khoản khác. Hãy mở bình thường, không chạy với quyền quản trị, rồi thử lại.",
    "Một chương trình khác, không phải NectarLink đã cài, đã phản hồi. Hãy dùng mật khẩu, rồi khởi động lại NectarLink.",
];
const ZH: [&str; 14] = [
    "用手机解锁",
    "请在手机上确认。",
    "解锁",
    "手机上未确认。",
    "此账户未设置用手机解锁。请在这台电脑的 NectarLink 中打开。",
    "手机未连接。请靠近并连接同一网络。",
    "尝试次数过多。请使用密码，或稍后再试。",
    "NectarLink 未在此账户下运行。",
    "Windows 未接受该密码。如果你改过密码，请在 NectarLink 中重新设置解锁。",
    "无法用手机解锁。请使用密码。",
    "重启后请先用密码登录一次，之后即可用手机解锁。",
    "NectarLink 正在处理另一个请求。请稍后再试。",
    "NectarLink 正以其他账户运行。请正常启动它，不要以管理员身份运行，然后重试。",
    "响应的不是已安装的 NectarLink。请使用密码，然后重新启动 NectarLink。",
];

const ZH_TW: [&str; 14] = [
    "用手機解鎖",
    "請在手機上確認。",
    "解鎖",
    "手機上未確認。",
    "這個帳戶尚未設定用手機解鎖。請在這部電腦的 NectarLink 中開啟。",
    "手機未連線。請靠近並連上同一個網路。",
    "嘗試次數過多。請使用密碼，或稍後再試。",
    "NectarLink 未在這個帳戶下執行。",
    "Windows 不接受這個密碼。如果你改過密碼，請在 NectarLink 中重新設定解鎖。",
    "無法用手機解鎖。請使用密碼。",
    "重新開機後請先用密碼登入一次，之後就能用手機解鎖。",
    "NectarLink 正在處理另一個要求。請稍後再試。",
    "NectarLink 正以其他帳戶執行。請以一般方式啟動，不要以系統管理員身分執行，然後再試一次。",
    "回應的不是已安裝的 NectarLink。請使用密碼，然後重新啟動 NectarLink。",
];
const AR: [&str; 14] = [
    "فتح القفل بالهاتف",
    "أكِّد على هاتفك.",
    "فتح القفل",
    "لم يتم التأكيد على الهاتف.",
    "هذا الحساب غير معدّ لفتح القفل بالهاتف. شغّله في NectarLink على هذا الكمبيوتر.",
    "هاتفك غير متصل. قرّبه، على الشبكة نفسها.",
    "محاولات كثيرة جدًا. استخدم كلمة المرور أو حاول لاحقًا.",
    "لا يعمل NectarLink لهذا الحساب.",
    "لم يقبل Windows كلمة المرور. إذا غيّرتها، فأعد إعداد فتح القفل في NectarLink.",
    "تعذّر فتح القفل بالهاتف. استخدم كلمة المرور.",
    "بعد إعادة التشغيل، استخدم كلمة المرور مرة واحدة. بعدها يمكنك فتح القفل بالهاتف.",
    "NectarLink مشغول بطلب آخر. حاول مجددًا بعد لحظات.",
    "يعمل NectarLink بحساب آخر. شغّله بشكل عادي، وليس كمسؤول، ثم حاول مجددًا.",
    "ردّ برنامج آخر غير NectarLink المثبَّت. استخدم كلمة المرور، ثم أعد تشغيل NectarLink.",
];
const FA: [&str; 14] = [
    "باز کردن قفل با گوشی",
    "روی گوشی تأیید کنید.",
    "باز کردن قفل",
    "روی گوشی تأیید نشد.",
    "باز کردن قفل با گوشی برای این حساب راه‌اندازی نشده است. آن را در NectarLink روی این کامپیوتر روشن کنید.",
    "گوشی وصل نیست. نزدیکش بیاورید و به همین شبکه وصل کنید.",
    "تلاش‌ها زیاد بود. از رمزتان استفاده کنید یا بعداً دوباره امتحان کنید.",
    "NectarLink برای این حساب در حال اجرا نیست.",
    "ویندوز رمز را قبول نکرد. اگر عوضش کرده‌اید، باز کردن قفل را در NectarLink دوباره راه‌اندازی کنید.",
    "قفل با گوشی باز نشد. از رمزتان استفاده کنید.",
    "بعد از ری‌استارت، یک بار از رمزتان استفاده کنید. بعد از آن می‌توانید قفل را با گوشی باز کنید.",
    "NectarLink مشغول درخواست دیگری است. چند لحظه دیگر دوباره امتحان کنید.",
    "NectarLink با حساب دیگری اجرا شده است. آن را عادی اجرا کنید، نه با دسترسی مدیر، و دوباره امتحان کنید.",
    "برنامه‌ای غیر از NectarLink نصب‌شده جواب داد. از رمزتان استفاده کنید و بعد NectarLink را ببندید و باز کنید.",
];
const FR: [&str; 14] = [
    "Déverrouiller avec le téléphone",
    "Confirmez sur votre téléphone.",
    "Déverrouiller",
    "Non confirmé sur le téléphone.",
    "Ce compte n'est pas configuré pour se déverrouiller avec un téléphone. Activez cette option dans NectarLink sur ce PC.",
    "Votre téléphone n'est pas connecté. Rapprochez-le, sur le même réseau.",
    "Trop d'essais. Utilisez votre mot de passe ou réessayez plus tard.",
    "NectarLink n'est pas ouvert pour ce compte.",
    "Windows n'a pas accepté le mot de passe. Si vous l'avez changé, configurez à nouveau le déverrouillage dans NectarLink.",
    "Impossible de déverrouiller avec le téléphone. Utilisez votre mot de passe.",
    "Après un redémarrage, utilisez une fois votre mot de passe. Vous pourrez ensuite déverrouiller avec votre téléphone.",
    "NectarLink traite une autre demande. Réessayez dans un instant.",
    "NectarLink est ouvert sous un autre compte. Lancez-le normalement, pas en tant qu'administrateur, puis réessayez.",
    "Un autre programme que le NectarLink installé a répondu. Utilisez votre mot de passe, puis redémarrez NectarLink.",
];
const ID: [&str; 14] = [
    "Buka kunci dengan ponsel",
    "Konfirmasi di ponsel Anda.",
    "Buka kunci",
    "Tidak dikonfirmasi di ponsel.",
    "Akun ini belum diatur untuk dibuka dengan ponsel. Aktifkan di NectarLink di PC ini.",
    "Ponsel Anda tidak terhubung. Dekatkan, di jaringan yang sama.",
    "Terlalu banyak percobaan. Gunakan kata sandi, atau coba lagi nanti.",
    "NectarLink tidak berjalan untuk akun ini.",
    "Windows tidak menerima kata sandinya. Jika Anda sudah mengubahnya, atur lagi pembukaan kunci di NectarLink.",
    "Tidak bisa membuka kunci dengan ponsel. Gunakan kata sandi.",
    "Setelah memulai ulang, gunakan kata sandi sekali. Setelah itu Anda bisa membuka kunci dengan ponsel.",
    "NectarLink sedang menangani permintaan lain. Coba lagi sebentar lagi.",
    "NectarLink berjalan di akun lain. Jalankan secara biasa, bukan sebagai administrator, lalu coba lagi.",
    "Yang menjawab bukan NectarLink yang terpasang. Gunakan kata sandi, lalu mulai ulang NectarLink.",
];
const KO: [&str; 14] = [
    "휴대폰으로 잠금 해제",
    "휴대폰에서 확인하세요.",
    "잠금 해제",
    "휴대폰에서 확인되지 않았습니다.",
    "이 계정은 휴대폰으로 잠금 해제하도록 설정되지 않았습니다. 이 PC의 NectarLink에서 켜세요.",
    "휴대폰이 연결되어 있지 않습니다. 같은 네트워크에서 가까이 두세요.",
    "시도 횟수가 너무 많습니다. 암호를 사용하거나 나중에 다시 시도하세요.",
    "이 계정에서 NectarLink가 실행되고 있지 않습니다.",
    "Windows에서 암호를 받아들이지 않았습니다. 암호를 바꿨다면 NectarLink에서 잠금 해제를 다시 설정하세요.",
    "휴대폰으로 잠금을 해제하지 못했습니다. 암호를 사용하세요.",
    "다시 시작한 뒤에는 암호를 한 번 사용하세요. 그다음부터 휴대폰으로 잠금을 해제할 수 있습니다.",
    "NectarLink가 다른 요청을 처리하고 있습니다. 잠시 후 다시 시도하세요.",
    "NectarLink가 다른 계정으로 실행 중입니다. 관리자 권한이 아닌 일반 방식으로 시작한 뒤 다시 시도하세요.",
    "설치된 NectarLink가 아닌 다른 프로그램이 응답했습니다. 암호를 사용한 뒤 NectarLink를 다시 시작하세요.",
];
const UK: [&str; 14] = [
    "Розблокувати телефоном",
    "Підтвердьте на телефоні.",
    "Розблокувати",
    "Не підтверджено на телефоні.",
    "Для цього облікового запису не налаштовано розблокування телефоном. Увімкніть його в NectarLink на цьому ПК.",
    "Телефон не підключено. Піднесіть його ближче, у тій самій мережі.",
    "Забагато спроб. Скористайтеся паролем або спробуйте пізніше.",
    "NectarLink не запущено для цього облікового запису.",
    "Windows не прийняла пароль. Якщо ви його змінили, налаштуйте розблокування в NectarLink знову.",
    "Не вдалося розблокувати телефоном. Скористайтеся паролем.",
    "Після перезавантаження один раз увійдіть із паролем. Потім можна буде розблоковувати телефоном.",
    "NectarLink зайнятий іншим запитом. Спробуйте ще раз за мить.",
    "NectarLink запущено під іншим обліковим записом. Запустіть його звичайним способом, не від імені адміністратора, і спробуйте ще раз.",
    "Відповів не встановлений NectarLink, а інша програма. Скористайтеся паролем, а потім перезапустіть NectarLink.",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Every language the app has a catalogue for, by its language ID.
    #[test]
    fn the_tile_speaks_every_language_the_app_does() {
        let ids = [
            ("ar", 0x0401),
            ("de", 0x0407),
            ("es", 0x0c0a),
            ("fa", 0x0429),
            ("fr", 0x040c),
            ("id", 0x0421),
            ("ja", 0x0411),
            ("ko", 0x0412),
            ("pl", 0x0415),
            ("pt_BR", 0x0416),
            ("ru", 0x0419),
            ("tr", 0x041f),
            ("uk", 0x0422),
            ("vi", 0x042a),
            ("zh_CN", 0x0804),
            ("zh_TW", 0x0404),
        ];
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/i18n");
        let mut found = 0;
        let mut titles = std::collections::HashSet::from([get(Text::Title, 0x0409)]);
        for entry in std::fs::read_dir(folder).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            let Some(language) = name.strip_prefix("nectarlink_").and_then(|n| n.strip_suffix(".ts")) else {
                continue;
            };
            let (_, id) = ids.iter().find(|(l, _)| *l == language).unwrap_or_else(|| {
                panic!("{language} has a catalogue: add its table here too");
            });
            assert!(titles.insert(get(Text::Title, *id)), "{language} has no table of its own");
            found += 1;
        }
        assert_eq!(found, ids.len());
        // Hong Kong and Macao read traditional characters, Singapore simplified ones.
        assert_eq!(get(Text::Title, 0x0c04), ZH_TW[0]);
        assert_eq!(get(Text::Title, 0x1404), ZH_TW[0]);
        assert_eq!(get(Text::Title, 0x1004), ZH[0]);
        assert_eq!(get(Text::Title, 0x0c07), DE[0], "Austria");
    }

    #[test]
    fn every_language_has_every_text_and_unknown_ones_get_english() {
        for table in [&EN, &AR, &DE, &ES, &FA, &FR, &ID, &JA, &KO, &PL, &PT, &RU, &TR, &UK, &VI, &ZH, &ZH_TW]
        {
            assert!(table.iter().all(|s| !s.is_empty() && !s.contains('\u{2014}')));
        }
        assert_eq!(get(Text::Unlock, 0x09), "Unlock");
        assert_eq!(get(Text::Unlock, 0x7f), "Unlock");
        assert_eq!(get(Text::Unlock, 0x07), "Entsperren");
        // The last text is in every table, at its place.
        assert_eq!(get(Text::OtherProgram, 0x09), EN[13]);
        assert_eq!(Text::OtherProgram as usize, EN.len() - 1);
    }
}
