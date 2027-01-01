; SPDX-License-Identifier: GPL-3.0-or-later
; Additional permission: LICENSES/APP-STORE-EXCEPTION.md
;
; The one message setup shows before its window can open, in the app's
; languages: too little free space to unpack that window. Windows' language
; decides, and English is first, for all others. The window has the same text
; in its catalogues (desktop/app/src/setup.rs, space_reason).

LoadLanguageFile "${NSISDIR}\Contrib\Language files\English.nlf"
LangString SpaceMessage ${LANG_ENGLISH} "NectarLink needs $R2 MB of free space on drive $R3, which has $R4 MB. Free up some space and try again."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\German.nlf"
LangString SpaceMessage ${LANG_GERMAN} "NectarLink braucht $R2 MB freien Speicherplatz auf Laufwerk $R3, dort sind nur $R4 MB frei. Gib etwas Speicher frei und versuch es noch einmal."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Japanese.nlf"
LangString SpaceMessage ${LANG_JAPANESE} "NectarLink にはドライブ $R3 に $R2 MB の空き容量が必要ですが、残りは $R4 MB です。空き容量を増やしてから、もう一度お試しください。"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\SimpChinese.nlf"
LangString SpaceMessage ${LANG_SIMPCHINESE} "NectarLink 需要驱动器 $R3 上有 $R2 MB 可用空间，目前只有 $R4 MB。请释放一些空间后重试。"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\TradChinese.nlf"
LangString SpaceMessage ${LANG_TRADCHINESE} "NectarLink 需要磁碟機 $R3 上有 $R2 MB 可用空間，目前只有 $R4 MB。請釋放一些空間後再試一次。"
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Turkish.nlf"
LangString SpaceMessage ${LANG_TURKISH} "NectarLink için $R3 sürücüsünde $R2 MB boş alan gerekiyor, şu anda $R4 MB var. Biraz yer açıp yeniden dene."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\PortugueseBR.nlf"
LangString SpaceMessage ${LANG_PORTUGUESEBR} "O NectarLink precisa de $R2 MB livres na unidade $R3, que tem $R4 MB. Libere espaço e tente de novo."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Vietnamese.nlf"
LangString SpaceMessage ${LANG_VIETNAMESE} "NectarLink cần $R2 MB dung lượng trống trên ổ $R3, hiện chỉ còn $R4 MB. Hãy giải phóng bớt dung lượng rồi thử lại."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Spanish.nlf"
LangString SpaceMessage ${LANG_SPANISH} "NectarLink necesita $R2 MB libres en la unidad $R3, que tiene $R4 MB. Libera algo de espacio e inténtalo de nuevo."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Russian.nlf"
LangString SpaceMessage ${LANG_RUSSIAN} "NectarLink нужно $R2 МБ свободного места на диске $R3, а там $R4 МБ. Освободите место и попробуйте снова."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Polish.nlf"
LangString SpaceMessage ${LANG_POLISH} "NectarLink potrzebuje $R2 MB wolnego miejsca na dysku $R3, a jest tam $R4 MB. Zwolnij trochę miejsca i spróbuj ponownie."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Ukrainian.nlf"
LangString SpaceMessage ${LANG_UKRAINIAN} "NectarLink потрібно $R2 МБ вільного місця на диску $R3, а там $R4 МБ. Звільніть місце та спробуйте ще раз."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Indonesian.nlf"
LangString SpaceMessage ${LANG_INDONESIAN} "NectarLink memerlukan ruang kosong $R2 MB di drive $R3, yang kini hanya punya $R4 MB. Kosongkan sebagian ruang, lalu coba lagi."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Korean.nlf"
LangString SpaceMessage ${LANG_KOREAN} "NectarLink를 설치하려면 $R3 드라이브에 $R2MB의 여유 공간이 필요하지만 $R4MB만 남아 있습니다. 공간을 확보한 후 다시 시도하세요."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Arabic.nlf"
LangString SpaceMessage ${LANG_ARABIC} "يحتاج NectarLink إلى مساحة خالية قدرها $R2 ميغابايت على محرك الأقراص $R3، والمتاح فيه $R4 ميغابايت. أفرغ بعض المساحة ثم حاول مرة أخرى."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\French.nlf"
LangString SpaceMessage ${LANG_FRENCH} "NectarLink a besoin de $R2 Mo d'espace libre sur le lecteur $R3, qui en a $R4 Mo. Libérez de l'espace et réessayez."
LoadLanguageFile "${NSISDIR}\Contrib\Language files\Farsi.nlf"
LangString SpaceMessage ${LANG_FARSI} "NectarLink به $R2 مگابایت فضای خالی در درایو $R3 نیاز دارد، ولی $R4 مگابایت خالی است. کمی فضا خالی کنید و دوباره امتحان کنید."
