; Nos messages de désinstallation, traduits. `hooks.nsh` les utilise.
; Les langues sont désignées par leur numéro Windows : ce fichier est lu avant qu'elles aient un nom.
; Un argument oublié arrête makensis ; une langue oubliée, le test `the_installer_speaks_every_language`.
; « interface » et « journaux » sont des noms de dossiers : ils ne se traduisent pas.

!macro RAZZIA_MESSAGES ID NOT_ERASED DATA_LEFT DELETE_FOLDER FILES_LEFT DELETE_FOLDERS
  LangString razziaNotErased ${ID} "${NOT_ERASED} $R1"
  LangString razziaDataLeft ${ID} "${DATA_LEFT}$\r$\n$\r$\n${DELETE_FOLDER}$\r$\n$R1"
  LangString razziaFilesLeft ${ID} "${FILES_LEFT}$\r$\n$\r$\n${DELETE_FOLDERS}$\r$\n$R1"
!macroend

; English
!insertmacro RAZZIA_MESSAGES 1033 \
  "Data not erased:" \
  "Razzia is uninstalled, but some of your data could not be erased. It may contain sign-ins to your stores." \
  "Restart the PC, then delete this folder:" \
  "Razzia is uninstalled, but some temporary files could not be erased." \
  "Restart the PC, then delete the “interface” and “journaux” folders in:"

; French
!insertmacro RAZZIA_MESSAGES 1036 \
  "Données non effacées :" \
  "Razzia est désinstallé, mais une partie de vos données n'a pas pu être effacée. Des connexions à vos boutiques peuvent s'y trouver." \
  "Redémarrez le PC, puis supprimez ce dossier :" \
  "Razzia est désinstallé, mais des fichiers temporaires n'ont pas pu être effacés." \
  "Redémarrez le PC, puis supprimez les dossiers « interface » et « journaux » dans :"

; Spanish
!insertmacro RAZZIA_MESSAGES 3082 \
  "Datos no borrados:" \
  "Razzia se ha desinstalado, pero no se ha podido borrar una parte de tus datos. Puede contener sesiones iniciadas en tus tiendas." \
  "Reinicia el PC y elimina esta carpeta:" \
  "Razzia se ha desinstalado, pero no se han podido borrar algunos archivos temporales." \
  "Reinicia el PC y elimina las carpetas «interface» y «journaux» en:"

; German
!insertmacro RAZZIA_MESSAGES 1031 \
  "Nicht gelöschte Daten:" \
  "Razzia ist deinstalliert, aber ein Teil Ihrer Daten konnte nicht gelöscht werden. Er kann Anmeldungen bei Ihren Shops enthalten." \
  "Starten Sie den PC neu und löschen Sie dann diesen Ordner:" \
  "Razzia ist deinstalliert, aber einige temporäre Dateien konnten nicht gelöscht werden." \
  "Starten Sie den PC neu und löschen Sie dann die Ordner „interface“ und „journaux“ in:"

; Italian
!insertmacro RAZZIA_MESSAGES 1040 \
  "Dati non eliminati:" \
  "Razzia è stato disinstallato, ma non è stato possibile eliminare una parte dei tuoi dati. Potrebbero contenere accessi ai tuoi negozi." \
  "Riavvia il PC, poi elimina questa cartella:" \
  "Razzia è stato disinstallato, ma non è stato possibile eliminare alcuni file temporanei." \
  "Riavvia il PC, poi elimina le cartelle «interface» e «journaux» in:"

; PortugueseBR
!insertmacro RAZZIA_MESSAGES 1046 \
  "Dados não apagados:" \
  "O Razzia foi desinstalado, mas parte dos seus dados não pôde ser apagada. Ela pode conter acessos às suas lojas." \
  "Reinicie o PC e exclua esta pasta:" \
  "O Razzia foi desinstalado, mas alguns arquivos temporários não puderam ser apagados." \
  "Reinicie o PC e exclua as pastas “interface” e “journaux” em:"

; Portuguese
!insertmacro RAZZIA_MESSAGES 2070 \
  "Dados não apagados:" \
  "O Razzia foi desinstalado, mas não foi possível apagar uma parte dos seus dados. Pode conter sessões iniciadas nas suas lojas." \
  "Reinicie o PC e elimine esta pasta:" \
  "O Razzia foi desinstalado, mas não foi possível apagar alguns ficheiros temporários." \
  "Reinicie o PC e elimine as pastas «interface» e «journaux» em:"

; Dutch
!insertmacro RAZZIA_MESSAGES 1043 \
  "Niet gewiste gegevens:" \
  "Razzia is verwijderd, maar een deel van je gegevens kon niet worden gewist. Er kunnen aanmeldingen bij je winkels in staan." \
  "Start de pc opnieuw op en verwijder daarna deze map:" \
  "Razzia is verwijderd, maar enkele tijdelijke bestanden konden niet worden gewist." \
  "Start de pc opnieuw op en verwijder daarna de mappen ‘interface’ en ‘journaux’ in:"

; Polish
!insertmacro RAZZIA_MESSAGES 1045 \
  "Nieusunięte dane:" \
  "Program Razzia został odinstalowany, ale części Twoich danych nie udało się usunąć. Mogą zawierać dane logowania do Twoich sklepów." \
  "Uruchom ponownie komputer, a następnie usuń ten folder:" \
  "Program Razzia został odinstalowany, ale niektórych plików tymczasowych nie udało się usunąć." \
  "Uruchom ponownie komputer, a następnie usuń foldery „interface” i „journaux” w:"

; Czech
!insertmacro RAZZIA_MESSAGES 1029 \
  "Nesmazaná data:" \
  "Aplikace Razzia je odinstalována, ale část vašich dat se nepodařilo smazat. Mohou obsahovat přihlášení k vašim obchodům." \
  "Restartujte počítač a poté odstraňte tuto složku:" \
  "Aplikace Razzia je odinstalována, ale některé dočasné soubory se nepodařilo smazat." \
  "Restartujte počítač a poté odstraňte složky „interface“ a „journaux“ v:"

; Slovak
!insertmacro RAZZIA_MESSAGES 1051 \
  "Nevymazané údaje:" \
  "Aplikácia Razzia je odinštalovaná, ale časť vašich údajov sa nepodarilo vymazať. Môžu obsahovať prihlásenia do vašich obchodov." \
  "Reštartujte počítač a potom odstráňte tento priečinok:" \
  "Aplikácia Razzia je odinštalovaná, ale niektoré dočasné súbory sa nepodarilo vymazať." \
  "Reštartujte počítač a potom odstráňte priečinky „interface“ a „journaux“ v:"

; Swedish
!insertmacro RAZZIA_MESSAGES 1053 \
  "Data som inte raderats:" \
  "Razzia är avinstallerat, men en del av dina data kunde inte raderas. De kan innehålla inloggningar till dina butiker." \
  "Starta om datorn och ta sedan bort den här mappen:" \
  "Razzia är avinstallerat, men några tillfälliga filer kunde inte raderas." \
  "Starta om datorn och ta sedan bort mapparna ”interface” och ”journaux” i:"

; Danish
!insertmacro RAZZIA_MESSAGES 1030 \
  "Data, der ikke blev slettet:" \
  "Razzia er afinstalleret, men en del af dine data kunne ikke slettes. De kan indeholde logins til dine butikker." \
  "Genstart pc'en, og slet derefter denne mappe:" \
  "Razzia er afinstalleret, men nogle midlertidige filer kunne ikke slettes." \
  "Genstart pc'en, og slet derefter mapperne »interface« og »journaux« i:"

; Norwegian
!insertmacro RAZZIA_MESSAGES 1044 \
  "Data som ikke ble slettet:" \
  "Razzia er avinstallert, men en del av dataene dine kunne ikke slettes. De kan inneholde innlogginger til butikkene dine." \
  "Start PC-en på nytt, og slett deretter denne mappen:" \
  "Razzia er avinstallert, men noen midlertidige filer kunne ikke slettes." \
  "Start PC-en på nytt, og slett deretter mappene «interface» og «journaux» i:"

; Finnish
!insertmacro RAZZIA_MESSAGES 1035 \
  "Poistamatta jääneet tiedot:" \
  "Razzia on poistettu, mutta osaa tiedoistasi ei voitu poistaa. Ne voivat sisältää kirjautumisia kauppoihisi." \
  "Käynnistä tietokone uudelleen ja poista sitten tämä kansio:" \
  "Razzia on poistettu, mutta joitakin väliaikaistiedostoja ei voitu poistaa." \
  "Käynnistä tietokone uudelleen ja poista sitten kansiot ”interface” ja ”journaux” sijainnista:"

; Hungarian
!insertmacro RAZZIA_MESSAGES 1038 \
  "Nem törölt adatok:" \
  "A Razzia eltávolítása megtörtént, de az adatai egy részét nem sikerült törölni. Ezek az áruházi bejelentkezéseit is tartalmazhatják." \
  "Indítsa újra a számítógépet, majd törölje ezt a mappát:" \
  "A Razzia eltávolítása megtörtént, de néhány ideiglenes fájlt nem sikerült törölni." \
  "Indítsa újra a számítógépet, majd törölje az „interface” és a „journaux” mappát itt:"

; Romanian
!insertmacro RAZZIA_MESSAGES 1048 \
  "Date neșterse:" \
  "Razzia a fost dezinstalat, dar o parte din datele tale nu a putut fi ștearsă. Poate conține autentificări la magazinele tale." \
  "Repornește PC-ul, apoi șterge acest folder:" \
  "Razzia a fost dezinstalat, dar unele fișiere temporare nu au putut fi șterse." \
  "Repornește PC-ul, apoi șterge folderele „interface” și „journaux” din:"

; Bulgarian
!insertmacro RAZZIA_MESSAGES 1026 \
  "Неизтрити данни:" \
  "Razzia е деинсталирана, но част от данните ви не можа да бъде изтрита. Тя може да съдържа влизания в магазините ви." \
  "Рестартирайте компютъра, след което изтрийте тази папка:" \
  "Razzia е деинсталирана, но някои временни файлове не можаха да бъдат изтрити." \
  "Рестартирайте компютъра, след което изтрийте папките „interface“ и „journaux“ в:"

; Greek
!insertmacro RAZZIA_MESSAGES 1032 \
  "Δεδομένα που δεν διαγράφηκαν:" \
  "Το Razzia απεγκαταστάθηκε, αλλά ένα μέρος των δεδομένων σας δεν ήταν δυνατό να διαγραφεί. Μπορεί να περιέχει συνδέσεις στα καταστήματά σας." \
  "Επανεκκινήστε τον υπολογιστή και μετά διαγράψτε αυτόν τον φάκελο:" \
  "Το Razzia απεγκαταστάθηκε, αλλά ορισμένα προσωρινά αρχεία δεν ήταν δυνατό να διαγραφούν." \
  "Επανεκκινήστε τον υπολογιστή και μετά διαγράψτε τους φακέλους «interface» και «journaux» στη θέση:"

; Turkish
!insertmacro RAZZIA_MESSAGES 1055 \
  "Silinmeyen veriler:" \
  "Razzia kaldırıldı, ancak verilerinizin bir kısmı silinemedi. Bu veriler mağazalarınızdaki oturumlarınızı içerebilir." \
  "Bilgisayarı yeniden başlatın, ardından bu klasörü silin:" \
  "Razzia kaldırıldı, ancak bazı geçici dosyalar silinemedi." \
  "Bilgisayarı yeniden başlatın, ardından şu konumdaki “interface” ve “journaux” klasörlerini silin:"

; Ukrainian
!insertmacro RAZZIA_MESSAGES 1058 \
  "Невидалені дані:" \
  "Razzia видалено, але частину ваших даних не вдалося стерти. Вони можуть містити дані входу до ваших магазинів." \
  "Перезавантажте комп'ютер, а потім видаліть цю папку:" \
  "Razzia видалено, але деякі тимчасові файли не вдалося стерти." \
  "Перезавантажте комп'ютер, а потім видаліть папки «interface» і «journaux» у:"

; Russian
!insertmacro RAZZIA_MESSAGES 1049 \
  "Неудалённые данные:" \
  "Razzia удалена, но часть ваших данных не удалось стереть. В них могут быть данные входа в ваши магазины." \
  "Перезагрузите компьютер, затем удалите эту папку:" \
  "Razzia удалена, но некоторые временные файлы не удалось стереть." \
  "Перезагрузите компьютер, затем удалите папки «interface» и «journaux» в:"

; Japanese
!insertmacro RAZZIA_MESSAGES 1041 \
  "消去されなかったデータ：" \
  "Razzia はアンインストールされましたが、データの一部を消去できませんでした。ストアへのログイン情報が含まれている可能性があります。" \
  "PC を再起動してから、次のフォルダーを削除してください：" \
  "Razzia はアンインストールされましたが、一部の一時ファイルを消去できませんでした。" \
  "PC を再起動してから、次の場所にある「interface」と「journaux」フォルダーを削除してください："

; Korean
!insertmacro RAZZIA_MESSAGES 1042 \
  "지워지지 않은 데이터:" \
  "Razzia가 제거되었지만 일부 데이터를 지우지 못했습니다. 스토어 로그인 정보가 남아 있을 수 있습니다." \
  "PC를 다시 시작한 후 다음 폴더를 삭제하세요:" \
  "Razzia가 제거되었지만 일부 임시 파일을 지우지 못했습니다." \
  "PC를 다시 시작한 후 다음 위치의 ‘interface’ 및 ‘journaux’ 폴더를 삭제하세요:"

; SimpChinese
!insertmacro RAZZIA_MESSAGES 2052 \
  "未清除的数据：" \
  "Razzia 已卸载，但您的部分数据未能清除，其中可能包含商店的登录信息。" \
  "请重启电脑，然后删除此文件夹：" \
  "Razzia 已卸载，但部分临时文件未能清除。" \
  "请重启电脑，然后删除以下位置中的“interface”和“journaux”文件夹："

; TradChinese
!insertmacro RAZZIA_MESSAGES 1028 \
  "未清除的資料：" \
  "Razzia 已解除安裝，但您的部分資料未能清除，其中可能包含商店的登入資訊。" \
  "請重新啟動電腦，然後刪除此資料夾：" \
  "Razzia 已解除安裝，但部分暫存檔案未能清除。" \
  "請重新啟動電腦，然後刪除以下位置中的「interface」和「journaux」資料夾："

; Indonesian
!insertmacro RAZZIA_MESSAGES 1057 \
  "Data yang tidak terhapus:" \
  "Razzia telah dihapus instalannya, tetapi sebagian data Anda tidak dapat dihapus. Data itu mungkin berisi login ke toko Anda." \
  "Mulai ulang PC, lalu hapus folder ini:" \
  "Razzia telah dihapus instalannya, tetapi beberapa file sementara tidak dapat dihapus." \
  "Mulai ulang PC, lalu hapus folder “interface” dan “journaux” di:"

; Vietnamese
!insertmacro RAZZIA_MESSAGES 1066 \
  "Dữ liệu chưa xóa được:" \
  "Razzia đã được gỡ cài đặt, nhưng một phần dữ liệu của bạn không xóa được. Dữ liệu đó có thể chứa thông tin đăng nhập vào các cửa hàng của bạn." \
  "Hãy khởi động lại máy tính, rồi xóa thư mục này:" \
  "Razzia đã được gỡ cài đặt, nhưng một số tệp tạm thời không xóa được." \
  "Hãy khởi động lại máy tính, rồi xóa các thư mục “interface” và “journaux” trong:"

; Thai
!insertmacro RAZZIA_MESSAGES 1054 \
  "ข้อมูลที่ลบไม่ได้:" \
  "ถอนการติดตั้ง Razzia แล้ว แต่ไม่สามารถลบข้อมูลบางส่วนของคุณได้ ข้อมูลนั้นอาจมีการลงชื่อเข้าใช้ร้านค้าของคุณ" \
  "รีสตาร์ตพีซี แล้วลบโฟลเดอร์นี้:" \
  "ถอนการติดตั้ง Razzia แล้ว แต่ไม่สามารถลบไฟล์ชั่วคราวบางไฟล์ได้" \
  "รีสตาร์ตพีซี แล้วลบโฟลเดอร์ “interface” และ “journaux” ใน:"

; Hindi
!insertmacro RAZZIA_MESSAGES 1081 \
  "न मिटाया गया डेटा:" \
  "Razzia अनइंस्टॉल हो गया है, लेकिन आपका कुछ डेटा मिटाया नहीं जा सका। उसमें आपके स्टोर के साइन-इन हो सकते हैं।" \
  "PC को रीस्टार्ट करें, फिर यह फ़ोल्डर हटाएँ:" \
  "Razzia अनइंस्टॉल हो गया है, लेकिन कुछ अस्थायी फ़ाइलें मिटाई नहीं जा सकीं।" \
  "PC को रीस्टार्ट करें, फिर इस जगह से “interface” और “journaux” फ़ोल्डर हटाएँ:"

; Arabic
!insertmacro RAZZIA_MESSAGES 1025 \
  "بيانات لم تُمحَ:" \
  "أُلغي تثبيت Razzia، لكن تعذّر محو جزء من بياناتك. قد يحتوي على عمليات تسجيل الدخول إلى متاجرك." \
  "أعد تشغيل الكمبيوتر، ثم احذف هذا المجلد:" \
  "أُلغي تثبيت Razzia، لكن تعذّر محو بعض الملفات المؤقتة." \
  "أعد تشغيل الكمبيوتر، ثم احذف المجلدين «interface» و«journaux» في:"

; Hebrew
!insertmacro RAZZIA_MESSAGES 1037 \
  "נתונים שלא נמחקו:" \
  "ההתקנה של Razzia הוסרה, אך לא ניתן היה למחוק חלק מהנתונים שלך. ייתכן שהם כוללים התחברויות לחנויות שלך." \
  "יש להפעיל מחדש את המחשב ואז למחוק את התיקייה הזו:" \
  "ההתקנה של Razzia הוסרה, אך לא ניתן היה למחוק כמה קבצים זמניים." \
  "יש להפעיל מחדש את המחשב ואז למחוק את התיקיות „interface” ו-„journaux” בתוך:"

; Seul texte que Tauri 2.13 a oublié en polonais. À retirer quand il l'aura : makensis signalera un doublon.
LangString noPermissionToCloseApp 1045 "Brak uprawnień do zamknięcia {{product_name}}. Zamknij aplikację i spróbuj ponownie"
