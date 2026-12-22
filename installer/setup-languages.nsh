; SPDX-License-Identifier: GPL-3.0-only
; Each setup message has the same six variants as the bundled application.
!macro SetupString key en fr pt ru vi zh
  LangString ${key} ${LANG_ENGLISH} "${en}"
  LangString ${key} ${LANG_FRENCH} "${fr}"
  LangString ${key} ${LANG_PORTUGUESEBR} "${pt}"
  LangString ${key} ${LANG_RUSSIAN} "${ru}"
  LangString ${key} ${LANG_VIETNAMESE} "${vi}"
  LangString ${key} ${LANG_SIMPCHINESE} "${zh}"
!macroend

!insertmacro SetupString NewerInstalled \
  "A newer version of SpaceClarity is already installed." \
  "Une version plus récente de SpaceClarity est déjà installée." \
  "Uma versão mais recente do SpaceClarity já está instalada." \
  "Уже установлена более новая версия SpaceClarity." \
  "Máy đã cài đặt phiên bản SpaceClarity mới hơn." \
  "已安装更高版本的 SpaceClarity。"

!insertmacro SetupString UpdateTitle \
  "Update SpaceClarity" \
  "Mettre à jour SpaceClarity" \
  "Atualizar o SpaceClarity" \
  "Обновление SpaceClarity" \
  "Cập nhật SpaceClarity" \
  "更新 SpaceClarity"

!insertmacro SetupString UpdateButton \
  "Update" "Mettre à jour" "Atualizar" "Обновить" "Cập nhật" "更新"

!insertmacro SetupString FolderCheckFailed \
  "Setup could not verify the program folder." \
  "Le programme d’installation n’a pas pu vérifier le dossier de l’application." \
  "O instalador não conseguiu verificar a pasta do programa." \
  "Не удалось проверить папку программы." \
  "Không thể kiểm tra thư mục chương trình." \
  "安装程序无法验证程序文件夹。"

!insertmacro SetupString RemoveCheckFailed \
  "SpaceClarity was not removed." \
  "SpaceClarity n’a pas été désinstallé." \
  "O SpaceClarity não foi removido." \
  "Удаление SpaceClarity не выполнено." \
  "SpaceClarity chưa được gỡ cài đặt." \
  "SpaceClarity 未卸载。"

!insertmacro SetupString HelperStart \
  "A required SpaceClarity component could not start." \
  "Un composant requis de SpaceClarity n’a pas pu démarrer." \
  "Não foi possível iniciar um componente necessário do SpaceClarity." \
  "Не удалось запустить необходимый компонент SpaceClarity." \
  "Không thể khởi động một thành phần cần thiết của SpaceClarity." \
  "无法启动 SpaceClarity 所需的组件。"

; $DirDetail holds a Windows status code, such as 0xC0000135.
!insertmacro SetupString ErrorCode \
  "Error code: $DirDetail" \
  "Code d’erreur : $DirDetail" \
  "Código de erro: $DirDetail" \
  "Код ошибки: $DirDetail" \
  "Mã lỗi: $DirDetail" \
  "错误代码：$DirDetail"

!insertmacro SetupString NeedAdministrator \
  "SpaceClarity Setup requires administrator privileges." \
  "L’installation de SpaceClarity exige des droits d’administrateur." \
  "É preciso ter privilégios de administrador para instalar o SpaceClarity." \
  "Для установки SpaceClarity требуются права администратора." \
  "Trình cài đặt SpaceClarity cần quyền quản trị viên." \
  "SpaceClarity 安装程序需要管理员权限。"

!insertmacro SetupString CannotRemove \
  "Close any program using this file, then run the uninstaller again." \
  "Fermez les programmes qui utilisent ce fichier, puis relancez la désinstallation." \
  "Feche os programas que usam este arquivo e execute o desinstalador novamente." \
  "Закройте программы, использующие этот файл, и повторите удаление." \
  "Đóng các chương trình đang dùng tệp này, sau đó chạy lại trình gỡ cài đặt." \
  "请关闭正在使用此文件的程序，然后重新运行卸载程序。"

!insertmacro SetupString StillListed \
  "SpaceClarity was removed, but Windows still lists it under Settings → Apps. Run SpaceClarity Setup to restore the entry, then uninstall SpaceClarity again." \
  "SpaceClarity a été supprimé, mais Windows l’affiche encore dans Paramètres → Applications. Exécutez l’installation de SpaceClarity pour rétablir l’entrée, puis désinstallez de nouveau SpaceClarity." \
  "O SpaceClarity foi removido, mas o Windows ainda o mostra em Configurações → Aplicativos. Execute a instalação do SpaceClarity para restaurar a entrada e desinstale o SpaceClarity novamente." \
  "SpaceClarity удалён, но Windows всё ещё показывает его в разделе «Параметры → Приложения». Запустите установку SpaceClarity, чтобы восстановить запись, а затем снова удалите SpaceClarity." \
  "SpaceClarity đã được gỡ bỏ, nhưng Windows vẫn liệt kê ứng dụng trong Cài đặt → Ứng dụng. Hãy chạy trình cài đặt SpaceClarity để khôi phục mục này, rồi gỡ cài đặt SpaceClarity lần nữa." \
  "SpaceClarity 已删除，但 Windows 仍在“设置 → 应用”中列出它。请运行 SpaceClarity 安装程序以恢复该条目，然后再次卸载 SpaceClarity。"

!insertmacro SetupString NeedWindows \
  "SpaceClarity requires 64-bit Windows 10 or later." \
  "SpaceClarity nécessite Windows 10 ou une version ultérieure, en 64 bits." \
  "O SpaceClarity requer o Windows 10 de 64 bits ou posterior." \
  "Для работы SpaceClarity требуется 64-разрядная версия Windows 10 или новее." \
  "SpaceClarity yêu cầu Windows 10 64 bit trở lên." \
  "SpaceClarity 需要 64 位 Windows 10 或更高版本。"

!insertmacro SetupString MissingRegistration \
  "Could not find the registered SpaceClarity installation." \
  "L’installation enregistrée de SpaceClarity est introuvable." \
  "Não foi possível localizar a instalação registrada do SpaceClarity." \
  "Не удалось найти зарегистрированную установку SpaceClarity." \
  "Không tìm thấy bản cài đặt SpaceClarity đã đăng ký." \
  "找不到已注册的 SpaceClarity 安装。"

!insertmacro SetupString RegisteredUninstaller \
  "Use the registered SpaceClarity uninstaller." \
  "Utilisez le programme de désinstallation enregistré de SpaceClarity." \
  "Use o desinstalador registrado do SpaceClarity." \
  "Используйте зарегистрированную программу удаления SpaceClarity." \
  "Hãy dùng trình gỡ cài đặt SpaceClarity đã đăng ký." \
  "请使用已注册的 SpaceClarity 卸载程序。"

!insertmacro SetupString InitFailed \
  "Could not initialise the SpaceClarity installation." \
  "Impossible de lancer l’installation de SpaceClarity." \
  "Não foi possível iniciar a instalação do SpaceClarity." \
  "Не удалось начать установку SpaceClarity." \
  "Không thể bắt đầu cài đặt SpaceClarity." \
  "无法启动 SpaceClarity 安装。"

!insertmacro SetupString RegisterFailed \
  "Could not register SpaceClarity. Rerun setup to repair the installation." \
  "Impossible d’enregistrer SpaceClarity. Relancez le programme d’installation pour réparer l’installation." \
  "Não foi possível registrar o SpaceClarity. Execute o instalador novamente para reparar a instalação." \
  "Не удалось зарегистрировать SpaceClarity. Повторно запустите установку для восстановления программы." \
  "Không thể đăng ký SpaceClarity. Hãy chạy lại trình cài đặt để sửa chữa." \
  "无法注册 SpaceClarity。请重新运行安装程序进行修复。"

!insertmacro SetupString ShortcutFailed \
  "Could not create the desktop and Start menu shortcuts." \
  "Impossible de créer les raccourcis du Bureau et du menu Démarrer." \
  "Não foi possível criar os atalhos na área de trabalho e no menu Iniciar." \
  "Не удалось создать ярлыки на рабочем столе и в меню «Пуск»." \
  "Không thể tạo lối tắt trên màn hình nền và menu Bắt đầu." \
  "无法在桌面和开始菜单中创建快捷方式。"

!insertmacro SetupString KeepReports \
  "Remove SpaceClarity from this computer? Each account’s settings, history and saved reports will be kept, normally in its own AppData\Local\SpaceClarity folder." \
  "Désinstaller SpaceClarity de cet ordinateur? Les paramètres, l’historique et les rapports de chaque compte seront conservés, normalement dans son propre dossier AppData\Local\SpaceClarity." \
  "Remover o SpaceClarity deste computador? As configurações, o histórico e os relatórios de cada conta serão mantidos, normalmente na pasta AppData\Local\SpaceClarity da própria conta." \
  "Удалить SpaceClarity с этого компьютера? Настройки, история и отчёты каждой учётной записи будут сохранены, обычно в её собственной папке AppData\Local\SpaceClarity." \
  "Gỡ SpaceClarity khỏi máy tính này? Các cài đặt, lịch sử và báo cáo của từng tài khoản sẽ được giữ lại, thường là trong thư mục AppData\Local\SpaceClarity riêng của tài khoản đó." \
  "要从这台计算机卸载 SpaceClarity 吗？每个账户的设置、历史记录和已保存的报告都会保留，通常位于该账户自己的 AppData\Local\SpaceClarity 文件夹中。"

!insertmacro SetupString GuardFixedDrive \
  "Choose a folder below the root of a local fixed drive." \
  "Choisissez un sous-dossier sur un disque fixe local." \
  "Escolha uma pasta abaixo da raiz de uma unidade fixa local." \
  "Выберите подпапку на локальном несъёмном диске." \
  "Chọn một thư mục con trên ổ đĩa cố định cục bộ." \
  "请选择本地固定驱动器根目录下的子文件夹。"

!insertmacro SetupString GuardFileSystem \
  "Choose a drive formatted with NTFS or ReFS." \
  "Choisissez un lecteur formaté en NTFS ou en ReFS." \
  "Escolha uma unidade formatada em NTFS ou ReFS." \
  "Выберите диск с файловой системой NTFS или ReFS." \
  "Chọn ổ đĩa được định dạng NTFS hoặc ReFS." \
  "请选择使用 NTFS 或 ReFS 格式的驱动器。"

!insertmacro SetupString GuardDesktop \
  "Choose a folder outside the SpaceClarity data folder on the desktop." \
  "Choisissez un emplacement à l’extérieur du dossier de données SpaceClarity sur le bureau." \
  "Escolha um local fora da pasta de dados do SpaceClarity na área de trabalho." \
  "Выберите расположение за пределами папки данных SpaceClarity на рабочем столе." \
  "Chọn vị trí bên ngoài thư mục dữ liệu SpaceClarity trên màn hình nền." \
  "请选择桌面上 SpaceClarity 数据文件夹以外的位置。"

!insertmacro SetupString GuardPlainPath \
  "Use the full path to an existing parent folder without links, junctions or aliases." \
  "Utilisez le chemin complet d’un dossier parent existant, sans lien, jonction ni alias." \
  "Use o caminho completo de uma pasta pai existente, sem links, junções ou aliases." \
  "Укажите полный путь к существующей родительской папке без ссылок, точек соединения и псевдонимов." \
  "Dùng đường dẫn đầy đủ đến thư mục mẹ hiện có, không qua liên kết, điểm nối hay bí danh." \
  "请使用现有父文件夹的完整路径，路径中不能包含链接、联接点或别名。"

!insertmacro SetupString GuardAccess \
  "Check that this location exists and that an administrator can read its permissions." \
  "Vérifiez que cet emplacement existe et qu’un administrateur peut consulter ses autorisations." \
  "Verifique se o local existe e se um administrador pode ler as permissões." \
  "Убедитесь, что этот путь существует и администратор может просмотреть права доступа." \
  "Kiểm tra xem vị trí này có tồn tại và quản trị viên có thể đọc quyền truy cập hay không." \
  "请确认此位置存在，并且管理员可以读取其权限。"

!insertmacro SetupString GuardOwner \
  "Use a folder whose owner and parent folder owners are Administrators, SYSTEM or TrustedInstaller." \
  "Choisissez un dossier dont le propriétaire et celui de chaque dossier parent est Administrateurs, SYSTEM ou TrustedInstaller." \
  "Escolha uma pasta que pertença a Administradores, SYSTEM ou TrustedInstaller, assim como todas as pastas pai." \
  "Выберите папку, которой, как и всеми её родительскими папками, владеют Администраторы, SYSTEM или TrustedInstaller." \
  "Chọn thư mục mà cả thư mục đó và các thư mục mẹ đều thuộc quyền sở hữu của Administrators, SYSTEM hoặc TrustedInstaller." \
  "请选择由管理员组、SYSTEM 或 TrustedInstaller 拥有的文件夹。其所有父文件夹也必须满足此条件。"

!insertmacro SetupString GuardRights \
  "Other accounts may be able to change this folder or its contents. Choose a protected location under Program Files." \
  "D’autres comptes pourraient modifier ce dossier ou son contenu. Choisissez un emplacement protégé dans Program Files." \
  "Outras contas podem alterar esta pasta ou seu conteúdo. Escolha um local protegido em Arquivos de Programas." \
  "Другие учётные записи могут изменить эту папку или её содержимое. Выберите защищённую папку в Program Files." \
  "Các tài khoản khác có thể thay đổi thư mục này hoặc nội dung bên trong. Hãy chọn vị trí được bảo vệ trong Program Files." \
  "其他账户可能有权更改此文件夹或其内容。请选择 Program Files 下受保护的位置。"

!insertmacro SetupString GuardOccupied \
  "A file already occupies this location. Choose another folder." \
  "Un fichier occupe déjà cet emplacement. Choisissez un autre dossier." \
  "Já existe um arquivo neste local. Escolha outra pasta." \
  "Здесь уже есть файл с таким именем. Выберите другую папку." \
  "Đã có tệp tại vị trí này. Hãy chọn thư mục khác." \
  "此位置已有同名文件。请选择其他文件夹。"

!insertmacro SetupString GuardRunning \
  "Exit SpaceClarity in Windows session $DirDetail, including the notification area icon, then try again." \
  "Quittez SpaceClarity dans la session Windows $DirDetail, y compris à partir de l’icône de la zone de notification, puis réessayez." \
  "Encerre o SpaceClarity na sessão $DirDetail do Windows, inclusive pelo ícone da área de notificação, e tente novamente." \
  "Завершите работу SpaceClarity в сеансе Windows $DirDetail через значок в области уведомлений и повторите попытку." \
  "Thoát hẳn SpaceClarity trong phiên Windows $DirDetail bằng biểu tượng trong vùng thông báo, rồi thử lại." \
  "请通过通知区域图标完全退出 Windows 会话 $DirDetail 中的 SpaceClarity，然后重试。"

!insertmacro SetupString GuardProcess \
  "Setup could not identify a running copy. Exit SpaceClarity in all Windows sessions and try again." \
  "Impossible d’identifier une instance en cours. Quittez SpaceClarity dans toutes les sessions Windows et réessayez." \
  "Não foi possível identificar uma cópia em execução. Encerre o SpaceClarity em todas as sessões do Windows e tente novamente." \
  "Не удалось определить запущенную копию программы. Закройте SpaceClarity во всех сеансах Windows и повторите попытку." \
  "Không xác định được bản đang chạy. Hãy thoát SpaceClarity trong mọi phiên Windows rồi thử lại." \
  "无法识别正在运行的程序副本。请退出所有 Windows 会话中的 SpaceClarity，然后重试。"

!insertmacro SetupString GuardUnexpected \
  "Move this item elsewhere before reinstalling. Apart from SpaceClarity’s own files, only Data and Languages can remain in the program folder." \
  "Déplacez cet élément avant la réinstallation. En dehors des fichiers de SpaceClarity, seuls les dossiers Data et Languages peuvent rester dans le dossier du programme." \
  "Mova este item antes de reinstalar. Além dos arquivos do próprio SpaceClarity, somente as pastas Data e Languages podem permanecer na pasta do programa." \
  "Переместите этот объект перед повторной установкой. Кроме файлов SpaceClarity, в папке программы можно оставить только Data и Languages." \
  "Di chuyển mục này trước khi cài đặt lại. Ngoài các tệp của SpaceClarity, chỉ được giữ hai thư mục Data và Languages trong thư mục chương trình." \
  "重新安装前请移走此项。除 SpaceClarity 自身的文件外，程序文件夹中只能保留 Data 和 Languages 文件夹。"

!insertmacro SetupString GuardDataAcl \
  "The Data folder permissions have changed. Ask an administrator to check them before reinstalling." \
  "Les autorisations du dossier Data ont changé. Demandez à un administrateur de les vérifier avant la réinstallation." \
  "As permissões da pasta Data mudaram. Peça a um administrador para verificá-las antes de reinstalar." \
  "Права доступа к папке Data изменились. Перед повторной установкой попросите администратора проверить их." \
  "Quyền truy cập thư mục Data đã thay đổi. Hãy nhờ quản trị viên kiểm tra trước khi cài đặt lại." \
  "Data 文件夹的权限已更改。请让管理员检查权限后再重新安装。"

!insertmacro SetupString GuardMarker \
  "Setup could not verify the SpaceClarity marker in Data. Keep your files and ask an administrator to check this folder." \
  "Impossible de vérifier le marqueur SpaceClarity dans Data. Conservez vos fichiers et demandez à un administrateur de vérifier ce dossier." \
  "Não foi possível verificar o marcador do SpaceClarity em Data. Preserve os arquivos e peça a um administrador para verificar a pasta." \
  "Не удалось проверить метку SpaceClarity в Data. Сохраните файлы и попросите администратора проверить эту папку." \
  "Không thể xác minh tệp đánh dấu SpaceClarity trong Data. Hãy giữ lại các tệp và nhờ quản trị viên kiểm tra thư mục này." \
  "无法验证 Data 中的 SpaceClarity 标记。请保留文件并让管理员检查此文件夹。"

!insertmacro SetupString GuardDictionary \
  "Move this item out of Languages. Only ordinary .axn2 dictionary files can remain there." \
  "Déplacez cet élément hors de Languages. Seuls les fichiers de dictionnaire .axn2 ordinaires peuvent y rester." \
  "Mova este item para fora de Languages. Apenas arquivos de dicionário .axn2 comuns podem permanecer lá." \
  "Переместите этот объект из Languages. В этой папке можно оставить только обычные файлы словарей .axn2." \
  "Di chuyển mục này ra khỏi Languages. Chỉ được giữ các tệp từ điển .axn2 thông thường tại đây." \
  "请将此项移出 Languages。该文件夹中只能保留普通的 .axn2 词典文件。"

!insertmacro SetupString GuardConflict \
  "Rename or move this file before reinstalling. Setup supplies a dictionary with the same name." \
  "Renommez ou déplacez ce fichier avant la réinstallation. Le programme fournit un dictionnaire du même nom." \
  "Renomeie ou mova este arquivo antes de reinstalar. O instalador fornece um dicionário com o mesmo nome." \
  "Переименуйте или переместите этот файл перед повторной установкой. В комплекте есть словарь с таким же именем." \
  "Đổi tên hoặc di chuyển tệp này trước khi cài đặt lại. Trình cài đặt cung cấp một từ điển cùng tên." \
  "请在重新安装前重命名或移走此文件。安装程序包含同名词典。"

!insertmacro SetupString GuardCreate \
  "Setup could not create a protected folder here. Check the drive and folder permissions." \
  "Impossible de créer un dossier protégé ici. Vérifiez les autorisations du lecteur et du dossier." \
  "Não foi possível criar uma pasta protegida aqui. Verifique as permissões da unidade e da pasta." \
  "Не удалось создать здесь защищённую папку. Проверьте права доступа к диску и папке." \
  "Không thể tạo thư mục được bảo vệ tại đây. Hãy kiểm tra quyền truy cập ổ đĩa và thư mục." \
  "无法在此处创建受保护的文件夹。请检查驱动器和文件夹的权限。"

!insertmacro SetupString GuardUnusable \
  "Standard user accounts must be able to open this folder and read and run the files Setup puts in it. Choose a protected location under Program Files." \
  "Les comptes d’utilisateur standard doivent pouvoir ouvrir ce dossier, ainsi que lire et exécuter les fichiers que le programme d’installation y place. Choisissez un emplacement protégé dans Program Files." \
  "As contas de usuário padrão precisam conseguir abrir esta pasta e ler e executar os arquivos que o instalador coloca nela. Escolha um local protegido em Arquivos de Programas." \
  "Обычные учётные записи должны иметь возможность открывать эту папку, а также читать и запускать файлы, которые в неё помещает установщик. Выберите защищённую папку в Program Files." \
  "Tài khoản người dùng tiêu chuẩn phải mở được thư mục này, đồng thời đọc và chạy được các tệp mà trình cài đặt đặt vào đó. Hãy chọn vị trí được bảo vệ trong Program Files." \
  "标准用户账户必须能够打开此文件夹，并能读取和运行安装程序放入其中的文件。请选择 Program Files 下受保护的位置。"

!insertmacro SetupString GuardItem \
  "Other accounts may be able to change this item in the SpaceClarity folder, or it is a link. Move it elsewhere, or ask an administrator to restore its permissions." \
  "D’autres comptes pourraient modifier cet élément du dossier SpaceClarity, ou il s’agit d’un lien. Déplacez-le ailleurs ou demandez à un administrateur de rétablir ses autorisations." \
  "Outras contas podem alterar este item da pasta do SpaceClarity, ou ele é um link. Mova-o para outro local ou peça a um administrador para restaurar as permissões dele." \
  "Другие учётные записи могут изменить этот объект в папке SpaceClarity, или это ссылка. Переместите его в другое место или попросите администратора восстановить права доступа к нему." \
  "Các tài khoản khác có thể thay đổi mục này trong thư mục SpaceClarity, hoặc đây là một liên kết. Hãy di chuyển mục này đi nơi khác hoặc nhờ quản trị viên khôi phục quyền truy cập của mục." \
  "其他账户可能有权更改 SpaceClarity 文件夹中的此项，或者此项是链接。请将其移到别处，或让管理员恢复其权限。"

!insertmacro SetupString GuardProtect \
  "Setup copied the files but could not protect this one so that only administrators can change it. Ask an administrator to check the SpaceClarity folder, then run Setup again." \
  "Le programme d’installation a copié les fichiers, mais n’a pas pu protéger celui-ci pour que seuls les administrateurs puissent le modifier. Demandez à un administrateur de vérifier le dossier SpaceClarity, puis relancez l’installation." \
  "O instalador copiou os arquivos, mas não conseguiu proteger este para que somente administradores possam alterá-lo. Peça a um administrador para verificar a pasta do SpaceClarity e execute o instalador novamente." \
  "Установщик скопировал файлы, но не смог защитить этот файл так, чтобы изменять его могли только администраторы. Попросите администратора проверить папку SpaceClarity и снова запустите установку." \
  "Trình cài đặt đã sao chép các tệp nhưng không thể bảo vệ tệp này để chỉ quản trị viên mới thay đổi được. Hãy nhờ quản trị viên kiểm tra thư mục SpaceClarity rồi chạy lại trình cài đặt." \
  "安装程序已复制文件，但无法保护此文件，使其只能由管理员更改。请让管理员检查 SpaceClarity 文件夹，然后重新运行安装程序。"

; Updates and removal cannot choose another folder. These replace the
; choose-a-folder advice for the registered installation.
!insertmacro SetupString GuardRegisteredLocation \
  "The registered SpaceClarity installation folder no longer meets Setup’s location requirements. Ask an administrator to check it." \
  "Le dossier d’installation enregistré de SpaceClarity ne respecte plus les exigences d’emplacement du programme d’installation. Demandez à un administrateur de le vérifier." \
  "A pasta de instalação registrada do SpaceClarity não atende mais aos requisitos de local do instalador. Peça a um administrador para verificá-la." \
  "Зарегистрированная папка установки SpaceClarity больше не соответствует требованиям установщика к расположению. Попросите администратора проверить её." \
  "Thư mục cài đặt SpaceClarity đã đăng ký không còn đáp ứng yêu cầu về vị trí của trình cài đặt. Hãy nhờ quản trị viên kiểm tra." \
  "已注册的 SpaceClarity 安装文件夹不再符合安装程序的位置要求。请让管理员检查。"

!insertmacro SetupString GuardInstalledPath \
  "The path to the SpaceClarity installation folder now passes through a link, junction or alias." \
  "Le chemin du dossier d’installation de SpaceClarity passe maintenant par un lien, une jonction ou un alias." \
  "O caminho da pasta de instalação do SpaceClarity agora passa por um link, uma junção ou um alias." \
  "Путь к папке установки SpaceClarity теперь проходит через ссылку, точку соединения или псевдоним." \
  "Đường dẫn đến thư mục cài đặt SpaceClarity hiện đi qua một liên kết, điểm nối hoặc bí danh." \
  "SpaceClarity 安装文件夹的路径现在经过链接、联接点或别名。"

!insertmacro SetupString GuardInstalledOwner \
  "The SpaceClarity installation folder, or a folder above it, is no longer owned by Administrators, SYSTEM or TrustedInstaller." \
  "Le dossier d’installation de SpaceClarity, ou un dossier parent, n’appartient plus à Administrateurs, SYSTEM ou TrustedInstaller." \
  "A pasta de instalação do SpaceClarity, ou uma pasta acima dela, não pertence mais a Administradores, SYSTEM ou TrustedInstaller." \
  "Папка установки SpaceClarity или одна из её родительских папок больше не принадлежит Администраторам, SYSTEM или TrustedInstaller." \
  "Thư mục cài đặt SpaceClarity, hoặc một thư mục cấp trên, không còn thuộc quyền sở hữu của Administrators, SYSTEM hoặc TrustedInstaller." \
  "SpaceClarity 安装文件夹或其上级文件夹的所有者已不再是管理员组、SYSTEM 或 TrustedInstaller。"

!insertmacro SetupString GuardInstalledRights \
  "Other accounts may now be able to change the SpaceClarity installation folder, its contents or a folder above it." \
  "D’autres comptes pourraient maintenant modifier le dossier d’installation de SpaceClarity, son contenu ou un dossier parent." \
  "Outras contas agora podem alterar a pasta de instalação do SpaceClarity, o conteúdo dela ou uma pasta acima dela." \
  "Другие учётные записи теперь могут изменить папку установки SpaceClarity, её содержимое или одну из родительских папок." \
  "Các tài khoản khác hiện có thể thay đổi thư mục cài đặt SpaceClarity, nội dung bên trong hoặc một thư mục cấp trên." \
  "其他账户现在可能有权更改 SpaceClarity 安装文件夹、其中的内容或其上级文件夹。"

!insertmacro SetupString GuardInstalledUnusable \
  "Standard user accounts can no longer open the SpaceClarity installation folder or read and run the files in it." \
  "Les comptes d’utilisateur standard ne peuvent plus ouvrir le dossier d’installation de SpaceClarity, ni lire et exécuter les fichiers qu’il contient." \
  "As contas de usuário padrão não conseguem mais abrir a pasta de instalação do SpaceClarity nem ler e executar os arquivos dela." \
  "Обычные учётные записи больше не могут открыть папку установки SpaceClarity или читать и запускать файлы в ней." \
  "Tài khoản người dùng tiêu chuẩn không còn mở được thư mục cài đặt SpaceClarity hoặc không đọc và chạy được các tệp trong đó." \
  "标准用户账户已无法打开 SpaceClarity 安装文件夹，或无法读取和运行其中的文件。"

!insertmacro SetupString RestoreBeforeUpdate \
  "An administrator must undo this change before SpaceClarity can be updated." \
  "Un administrateur doit annuler cette modification avant la mise à jour de SpaceClarity." \
  "Um administrador precisa desfazer essa alteração antes que o SpaceClarity possa ser atualizado." \
  "Администратор должен отменить это изменение, прежде чем SpaceClarity можно будет обновить." \
  "Quản trị viên cần hoàn tác thay đổi này trước khi có thể cập nhật SpaceClarity." \
  "管理员必须先撤销此更改，才能更新 SpaceClarity。"

!insertmacro SetupString RestoreBeforeRemoval \
  "An administrator must undo this change before SpaceClarity can be removed." \
  "Un administrateur doit annuler cette modification avant la désinstallation de SpaceClarity." \
  "Um administrador precisa desfazer essa alteração antes que o SpaceClarity possa ser removido." \
  "Администратор должен отменить это изменение, прежде чем SpaceClarity можно будет удалить." \
  "Quản trị viên cần hoàn tác thay đổi này trước khi có thể gỡ cài đặt SpaceClarity." \
  "管理员必须先撤销此更改，才能卸载 SpaceClarity。"

!insertmacro SetupString SetupBusy \
  "Another SpaceClarity Setup or uninstaller is already running on this PC. Finish or close it, then try again." \
  "Un autre programme d’installation ou de désinstallation de SpaceClarity est déjà en cours sur ce PC. Terminez-le ou fermez-le, puis réessayez." \
  "Outro instalador ou desinstalador do SpaceClarity já está em execução neste PC. Conclua ou feche-o e tente novamente." \
  "На этом ПК уже запущена другая программа установки или удаления SpaceClarity. Завершите или закройте её и повторите попытку." \
  "Một trình cài đặt hoặc gỡ cài đặt SpaceClarity khác đang chạy trên máy này. Hãy hoàn tất hoặc đóng nó rồi thử lại." \
  "此电脑上已有另一个 SpaceClarity 安装或卸载程序正在运行。请完成或关闭它，然后重试。"

!insertmacro SetupString SetupChanged \
  "SpaceClarity was installed, updated or removed while this window was open. Nothing was changed. Close this window and start again." \
  "SpaceClarity a été installé, mis à jour ou supprimé pendant que cette fenêtre était ouverte. Rien n’a été modifié. Fermez cette fenêtre et recommencez." \
  "O SpaceClarity foi instalado, atualizado ou removido enquanto esta janela estava aberta. Nada foi alterado. Feche esta janela e comece de novo." \
  "SpaceClarity был установлен, обновлён или удалён, пока это окно было открыто. Ничего не изменено. Закройте это окно и начните заново." \
  "SpaceClarity đã được cài đặt, cập nhật hoặc gỡ bỏ trong lúc cửa sổ này đang mở. Không có gì bị thay đổi. Hãy đóng cửa sổ này và bắt đầu lại." \
  "此窗口打开期间，SpaceClarity 已被安装、更新或卸载。未进行任何更改。请关闭此窗口并重新开始。"

!insertmacro SetupString InstallTitle \
  "Install SpaceClarity" \
  "Installer SpaceClarity" \
  "Instalar o SpaceClarity" \
  "Установка SpaceClarity" \
  "Cài đặt SpaceClarity" \
  "安装 SpaceClarity"

!insertmacro SetupString SetupCaption \
  "Setup" \
  "Installation" \
  "Instalação" \
  "Установка" \
  "Cài đặt" \
  "安装"

!insertmacro SetupString UpdateCaption \
  "Update" \
  "Mise à jour" \
  "Atualização" \
  "Обновление" \
  "Cập nhật" \
  "更新"

!insertmacro SetupString MaintenanceCaption \
  "Maintenance" \
  "Maintenance" \
  "Manutenção" \
  "Обслуживание" \
  "Bảo trì" \
  "维护"

!insertmacro SetupString VerifyCaption \
  "Verification" \
  "Vérification" \
  "Verificação" \
  "Проверка" \
  "Xác minh" \
  "验证"

!insertmacro SetupString MaintainTitle \
  "Maintain SpaceClarity" \
  "Maintenance de SpaceClarity" \
  "Manutenção do SpaceClarity" \
  "Обслуживание SpaceClarity" \
  "Bảo trì SpaceClarity" \
  "维护 SpaceClarity"

!insertmacro SetupString RemoveTitle \
  "Remove SpaceClarity" \
  "Désinstaller SpaceClarity" \
  "Remover o SpaceClarity" \
  "Удаление SpaceClarity" \
  "Gỡ cài đặt SpaceClarity" \
  "卸载 SpaceClarity"

!insertmacro SetupString VerifyTitle \
  "Check SpaceClarity" \
  "Vérifier SpaceClarity" \
  "Verificar o SpaceClarity" \
  "Проверка SpaceClarity" \
  "Kiểm tra SpaceClarity" \
  "检查 SpaceClarity"

!insertmacro SetupString RepairTitle \
  "Repair SpaceClarity" \
  "Réparer SpaceClarity" \
  "Reparar o SpaceClarity" \
  "Восстановление SpaceClarity" \
  "Sửa chữa SpaceClarity" \
  "修复 SpaceClarity"

!insertmacro SetupString InstallWelcome \
  "Setup will check your computer before installing SpaceClarity and its offline Help in Program Files." \
  "Votre ordinateur sera vérifié avant l’installation de SpaceClarity et de son aide hors ligne dans Program Files." \
  "O instalador verificará o computador antes de instalar o SpaceClarity e a ajuda offline em Arquivos de Programas." \
  "Установщик проверит компьютер перед установкой SpaceClarity и автономной справки в папку Program Files." \
  "Trình cài đặt sẽ kiểm tra máy tính trước khi cài SpaceClarity và tài liệu trợ giúp ngoại tuyến vào Program Files." \
  "安装程序将先检查此电脑，然后将 SpaceClarity 和离线帮助安装到 Program Files 文件夹。"

!insertmacro SetupString UpdateWelcome \
  "This updates the program, languages and Help in place. Your settings, history and reports stay in place." \
  "Le programme, les langues et l’aide seront mis à jour sur place. Vos paramètres, votre historique et vos rapports seront conservés." \
  "O programa, os idiomas e a ajuda serão atualizados na mesma pasta. Suas configurações, seu histórico e seus relatórios serão mantidos." \
  "Программа, языковые файлы и справка будут обновлены в той же папке. Настройки, история и отчёты сохранятся." \
  "Chương trình, các gói ngôn ngữ và tài liệu trợ giúp sẽ được cập nhật tại chỗ. Cài đặt, lịch sử và báo cáo sẽ được giữ nguyên." \
  "将在原位置更新程序、语言包和帮助。您的设置、历史记录和报告将保持不变。"

!insertmacro SetupString MaintainWelcome \
  "Check files, repair SpaceClarity, restore shortcuts or remove the program." \
  "Vérifiez les fichiers, réparez SpaceClarity, rétablissez les raccourcis ou désinstallez le programme." \
  "Verifique os arquivos, repare o SpaceClarity, restaure os atalhos ou remova o programa." \
  "Проверьте файлы, восстановите программу или ярлыки либо удалите SpaceClarity." \
  "Kiểm tra tệp, sửa chữa SpaceClarity, khôi phục lối tắt hoặc gỡ cài đặt chương trình." \
  "您可以检查文件、修复 SpaceClarity、恢复快捷方式或卸载程序。"

!insertmacro SetupString CloseFirst \
  "Close SpaceClarity before continuing." \
  "Fermez SpaceClarity avant de continuer." \
  "Feche o SpaceClarity antes de continuar." \
  "Чтобы продолжить, закройте SpaceClarity." \
  "Đóng SpaceClarity trước khi tiếp tục." \
  "请先关闭 SpaceClarity，再继续操作。"

!insertmacro SetupString DataKept \
  "Your settings, history and reports stay in place." \
  "Vos paramètres, votre historique et vos rapports seront conservés." \
  "Suas configurações, seu histórico e seus relatórios serão mantidos." \
  "Настройки, история и отчёты сохранятся." \
  "Cài đặt, lịch sử và báo cáo sẽ được giữ nguyên." \
  "您的设置、历史记录和报告将保持不变。"

!insertmacro SetupString RemoveWelcome \
  "Close SpaceClarity in every Windows account. Setup will check for open files before you confirm removal." \
  "Fermez SpaceClarity dans chaque session Windows. Les fichiers ouverts seront vérifiés avant la confirmation de la désinstallation." \
  "Feche o SpaceClarity em todas as contas do Windows. O instalador verificará se há arquivos abertos antes de você confirmar a remoção." \
  "Закройте SpaceClarity во всех сеансах Windows. Перед подтверждением удаления установщик проверит, остались ли открытые файлы." \
  "Đóng SpaceClarity trong mọi tài khoản Windows. Trình cài đặt sẽ kiểm tra xem có tệp nào đang mở trước khi bạn xác nhận gỡ cài đặt." \
  "请关闭所有 Windows 账户中正在运行的 SpaceClarity。确认卸载前，安装程序将检查是否有文件正在使用。"

!insertmacro SetupString NewVersion \
  "New version" \
  "Nouvelle version" \
  "Nova versão" \
  "Новая версия" \
  "Phiên bản mới" \
  "新版本"

!insertmacro SetupString InstalledLabel \
  "Installed" \
  "Version installée" \
  "Versão instalada" \
  "Установленная версия" \
  "Đã cài đặt" \
  "已安装"

!insertmacro SetupString UnknownText \
  "Windows could not read the installed version. Setup will ask before replacing any program files." \
  "Windows n’a pas pu lire la version installée. Vous devrez confirmer le remplacement des fichiers du programme." \
  "O Windows não conseguiu ler a versão instalada. O instalador pedirá confirmação antes de substituir os arquivos." \
  "Windows не удалось определить установленную версию. Перед заменой файлов потребуется ваше подтверждение." \
  "Windows không đọc được phiên bản đã cài đặt. Trình cài đặt sẽ hỏi bạn trước khi thay thế tệp chương trình." \
  "Windows 无法读取已安装的版本号。安装程序将在替换程序文件前征求您的同意。"

!insertmacro SetupString UnknownConfirm \
  "Replace the copy with an unknown version and keep your settings and reports?" \
  "Remplacer la copie de version inconnue et conserver vos paramètres et rapports?" \
  "Substituir a cópia de versão desconhecida e manter suas configurações e seus relatórios?" \
  "Заменить копию неизвестной версии и сохранить настройки и отчёты?" \
  "Thay thế bản cài đặt chưa rõ phiên bản và giữ lại cài đặt cùng báo cáo của bạn?" \
  "要替换版本未知的程序并保留您的设置和报告吗？"

!insertmacro SetupString ChooseAction \
  "Select one action for this installation." \
  "Choisissez une action pour cette installation." \
  "Escolha uma ação para esta instalação." \
  "Выберите действие для установленной программы." \
  "Chọn một thao tác cho bản cài đặt này." \
  "请选择要对当前安装执行的操作。"

!insertmacro SetupString RepairOption \
  "&Repair program and Help" \
  "&Réparer le programme et l’aide" \
  "&Reparar o programa e a ajuda" \
  "&Восстановить программу и справку" \
  "&Sửa chương trình và tài liệu trợ giúp" \
  "修复程序和帮助(&R)"

!insertmacro SetupString RepairNote \
  "Restore damaged files and rebuild shortcuts." \
  "Restaurer les fichiers endommagés et les raccourcis." \
  "Restaurar arquivos danificados e recriar atalhos." \
  "Восстановить файлы и заново создать ярлыки." \
  "Khôi phục tệp hỏng và tạo lại lối tắt." \
  "恢复损坏的文件并重新创建快捷方式。"

!insertmacro SetupString CheckOption \
  "&Check installed files" \
  "&Vérifier les fichiers installés" \
  "&Verificar os arquivos instalados" \
  "&Проверить установленные файлы" \
  "&Kiểm tra tệp đã cài đặt" \
  "检查已安装的文件(&V)"

!insertmacro SetupString CheckTitle \
  "Check installed files" \
  "Vérifier les fichiers installés" \
  "Verificar os arquivos instalados" \
  "Проверить установленные файлы" \
  "Kiểm tra tệp đã cài đặt" \
  "检查已安装的文件"

!insertmacro SetupString CheckNote \
  "Compare files with this release without changing them." \
  "Comparer les fichiers à cette version sans les modifier." \
  "Comparar os arquivos com os desta versão sem alterá-los." \
  "Сравнить файлы с этой версией, не меняя их." \
  "Đối chiếu tệp với phiên bản này mà không thay đổi tệp." \
  "将已安装的文件与此版本进行比较，不更改任何文件。"

!insertmacro SetupString LinksOption \
  "Restore &shortcuts only" \
  "Rétablir uniquement les ra&ccourcis" \
  "Restaurar apenas os a&talhos" \
  "Восстановить только &ярлыки" \
  "Chỉ khôi &phục lối tắt" \
  "仅恢复快捷方式(&S)"

!insertmacro SetupString LinksTitle \
  "Restore shortcuts" \
  "Rétablir les raccourcis" \
  "Restaurar atalhos" \
  "Восстановить ярлыки" \
  "Khôi phục lối tắt" \
  "恢复快捷方式"

!insertmacro SetupString LinksNote \
  "Check files before restoring desktop and Start menu links." \
  "Vérifier les fichiers avant de rétablir les raccourcis." \
  "Verificar os arquivos antes de restaurar os atalhos." \
  "Проверить файлы перед восстановлением ярлыков." \
  "Kiểm tra tệp rồi tạo lại lối tắt ở màn hình và menu Bắt đầu." \
  "先检查文件，再恢复桌面和开始菜单中的快捷方式。"

!insertmacro SetupString RemoveOption \
  "Rem&ove SpaceClarity" \
  "&Désinstaller SpaceClarity" \
  "Rem&over o SpaceClarity" \
  "&Удалить SpaceClarity" \
  "&Gỡ cài đặt SpaceClarity" \
  "卸载 SpaceClarity(&O)"

!insertmacro SetupString RemoveNote \
  "Remove the program and keep your settings and reports." \
  "Désinstaller en conservant vos paramètres et rapports." \
  "Remover o programa e manter configurações e relatórios." \
  "Удалить программу, сохранив настройки и отчёты." \
  "Gỡ chương trình, giữ lại cài đặt và báo cáo." \
  "卸载程序并保留您的设置和报告。"

!insertmacro SetupString SystemChecks \
  "System checks" \
  "Vérification du système" \
  "Verificação do sistema" \
  "Проверка системы" \
  "Kiểm tra hệ thống" \
  "系统检查"

!insertmacro SetupString Checking \
  "Checking your computer…" \
  "Vérification de votre ordinateur…" \
  "Verificando o computador…" \
  "Проверка компьютера…" \
  "Đang kiểm tra máy tính…" \
  "正在检查此电脑…"

!insertmacro SetupString ActionNeeded \
  "Action needed" \
  "Intervention requise" \
  "Ação necessária" \
  "Требуется вмешательство" \
  "Cần xử lý" \
  "需要处理"

!insertmacro SetupString Differences \
  "Differences found" \
  "Différences détectées" \
  "Diferenças encontradas" \
  "Найдены различия" \
  "Phát hiện khác biệt" \
  "发现差异"

!insertmacro SetupString Passed \
  "Checks passed" \
  "Vérifications réussies" \
  "Verificações bem-sucedidas" \
  "Проверки пройдены" \
  "Đã kiểm tra thành công" \
  "检查通过"

!insertmacro SetupString Retry \
  "Check &again" \
  "&Vérifier à nouveau" \
  "Verificar &novamente" \
  "Проверить &снова" \
  "&Kiểm tra lại" \
  "重新检查(&A)"

!insertmacro SetupString Copy \
  "&Copy details" \
  "&Copier les détails" \
  "&Copiar detalhes" \
  "&Копировать сведения" \
  "&Sao chép chi tiết" \
  "复制详细信息(&D)"

!insertmacro SetupString GoBack \
  "You can still go back or cancel." \
  "Vous pouvez encore revenir en arrière ou annuler." \
  "Você ainda pode voltar ou cancelar." \
  "Вы ещё можете вернуться назад или отменить действие." \
  "Bạn vẫn có thể quay lại hoặc hủy." \
  "您仍可返回上一步或取消操作。"

!insertmacro SetupString NoChanges \
  "No files or shortcuts changed." \
  "Aucun fichier ni raccourci n’a été modifié." \
  "Nenhum arquivo ou atalho foi alterado." \
  "Файлы и ярлыки не изменены." \
  "Không có tệp hay lối tắt nào bị thay đổi." \
  "未更改任何文件或快捷方式。"

!insertmacro SetupString NoWrites \
  "No program files will be written." \
  "Aucun fichier du programme ne sera écrit." \
  "Nenhum arquivo do programa será gravado." \
  "Файлы программы записываться не будут." \
  "Sẽ không ghi tệp chương trình nào." \
  "不会写入任何程序文件。"

!insertmacro SetupString SpaceUnknown \
  "Windows could not report the free space. Check the drives and try again." \
  "Windows n’a pas pu déterminer l’espace libre. Vérifiez les lecteurs et réessayez." \
  "O Windows não informou o espaço livre. Verifique as unidades e tente novamente." \
  "Windows не удалось определить объём свободного места. Проверьте диски и повторите попытку." \
  "Windows không xác định được dung lượng trống. Hãy kiểm tra các ổ đĩa rồi thử lại." \
  "Windows 无法获取可用空间信息。请检查驱动器后重试。"

!insertmacro SetupString FreeLabel \
  "Available" \
  "Disponible" \
  "Disponível" \
  "Свободно" \
  "Còn trống" \
  "可用空间"

!insertmacro SetupString NeededLabel \
  "Needed during setup" \
  "Requis pour l’installation" \
  "Necessário para instalar" \
  "Нужно для установки" \
  "Cần khi cài đặt" \
  "安装时需要"

!insertmacro SetupString NeedsSpace \
  "Setup needs more space to unpack and verify the files." \
  "Il faut plus d’espace pour extraire et vérifier les fichiers." \
  "É preciso mais espaço para extrair e verificar os arquivos." \
  "Для распаковки и проверки файлов нужно больше места." \
  "Cần thêm dung lượng để giải nén và xác minh các tệp." \
  "安装程序需要更多空间来解压和验证文件。"

!insertmacro SetupString Ready \
  "The installation folder passed the checks." \
  "Le dossier d’installation a passé les vérifications." \
  "A pasta de instalação passou nas verificações." \
  "Папка установки прошла проверку." \
  "Thư mục cài đặt đáp ứng các yêu cầu." \
  "安装文件夹已通过检查。"

!insertmacro SetupString RetryHint \
  "Resolve the issue above, then run the checks again." \
  "Corrigez le problème ci-dessus, puis relancez la vérification." \
  "Resolva o problema acima e repita a verificação." \
  "Устраните указанную проблему и повторите проверку." \
  "Hãy xử lý vấn đề trên rồi kiểm tra lại." \
  "请先解决上述问题，然后重新检查。"

!insertmacro SetupString RepairFirst \
  "Choose Repair program and Help before restoring shortcuts." \
  "Sélectionnez Réparer le programme et l’aide avant de rétablir les raccourcis." \
  "Escolha Reparar o programa e a ajuda antes de restaurar os atalhos." \
  "Прежде чем восстановить ярлыки, выберите «Восстановить программу и справку»." \
  "Chọn Sửa chương trình và tài liệu trợ giúp trước khi khôi phục lối tắt." \
  "请先选择修复程序和帮助，再恢复快捷方式。"

!insertmacro SetupString NotInstalled \
  "No installed program detected" \
  "Aucune installation détectée" \
  "Nenhuma instalação detectada" \
  "Установленная программа не найдена" \
  "Chưa tìm thấy bản cài đặt nào" \
  "未检测到已安装的程序"

!insertmacro SetupString NotMatching \
  "Run Setup for the installed version to check these files." \
  "Pour vérifier ces fichiers, utilisez le programme d’installation de la même version." \
  "Use o instalador da versão instalada para verificar estes arquivos." \
  "Для проверки файлов запустите установщик той же версии, что и программа." \
  "Hãy chạy trình cài đặt đúng phiên bản đã cài để kiểm tra các tệp này." \
  "请运行与已安装版本相匹配的安装程序来检查这些文件。"

!insertmacro SetupString ReportOk \
  "Matched" \
  "Identiques" \
  "Idênticos" \
  "Совпадают" \
  "Trùng khớp" \
  "匹配"

!insertmacro SetupString ReportGone \
  "Missing" \
  "Manquants" \
  "Ausentes" \
  "Отсутствуют" \
  "Thiếu" \
  "缺失"

!insertmacro SetupString ReportBad \
  "Changed" \
  "Modifiés" \
  "Alterados" \
  "Изменены" \
  "Đã thay đổi" \
  "已更改"

!insertmacro SetupString ReportUnreadable \
  "Unreadable" \
  "Illisibles" \
  "Ilegíveis" \
  "Не читаются" \
  "Không đọc được" \
  "无法读取"

!insertmacro SetupString ReportWritten \
  "Written" \
  "Écrits" \
  "Gravados" \
  "Записано" \
  "Đã ghi" \
  "已写入"

!insertmacro SetupString ReportUnchanged \
  "Unchanged" \
  "Inchangés" \
  "Inalterados" \
  "Без изменений" \
  "Giữ nguyên" \
  "未更改"

!insertmacro SetupString VerifyFailed \
  "Setup could not finish checking the files. Run Setup again." \
  "La vérification des fichiers n’a pas abouti. Relancez le programme d’installation." \
  "Não foi possível concluir a verificação dos arquivos. Execute o instalador novamente." \
  "Не удалось завершить проверку файлов. Запустите установщик ещё раз." \
  "Không thể hoàn tất kiểm tra tệp. Hãy chạy lại trình cài đặt." \
  "无法完成文件检查。请重新运行安装程序。"

!insertmacro SetupString TransactionFailed \
  "Setup could not apply the files. Check the installation folder and try again." \
  "Impossible d’installer les fichiers. Vérifiez le dossier d’installation et réessayez." \
  "Não foi possível instalar os arquivos. Verifique a pasta de instalação e tente novamente." \
  "Не удалось установить файлы. Проверьте папку установки и повторите попытку." \
  "Không thể cài các tệp. Hãy kiểm tra thư mục cài đặt rồi thử lại." \
  "无法安装文件。请检查安装文件夹后重试。"

!insertmacro SetupString Interrupted \
  "Setup could not finish an earlier installation that was interrupted. Restart Windows and try again. If you see this message again, check whether this folder holds files that do not belong to SpaceClarity." \
  "Le programme d’installation n’a pas pu terminer une installation interrompue. Redémarrez Windows et réessayez. Si ce message revient, vérifiez si ce dossier contient des fichiers étrangers à SpaceClarity." \
  "O instalador não conseguiu concluir uma instalação anterior que foi interrompida. Reinicie o Windows e tente novamente. Se esta mensagem aparecer de novo, verifique se esta pasta contém arquivos que não são do SpaceClarity." \
  "Не удалось завершить прерванную ранее установку. Перезагрузите Windows и повторите попытку. Если сообщение появится снова, проверьте, нет ли в этой папке файлов, не относящихся к SpaceClarity." \
  "Trình cài đặt không thể hoàn tất lần cài đặt trước đã bị gián đoạn. Hãy khởi động lại Windows rồi thử lại. Nếu thông báo này lại xuất hiện, hãy kiểm tra xem thư mục này có tệp nào không thuộc SpaceClarity hay không." \
  "安装程序无法完成先前中断的安装。请重启 Windows 后重试。如果再次看到此消息，请检查此文件夹中是否有不属于 SpaceClarity 的文件。"

!insertmacro SetupString DataTitle \
  "Your SpaceClarity files" \
  "Vos fichiers SpaceClarity" \
  "Seus arquivos do SpaceClarity" \
  "Ваши файлы SpaceClarity" \
  "Tệp SpaceClarity của bạn" \
  "您的 SpaceClarity 文件"

!insertmacro SetupString DataSubtitle \
  "Where SpaceClarity keeps your files." \
  "Où SpaceClarity conserve vos fichiers." \
  "Onde o SpaceClarity salva seus arquivos." \
  "Где SpaceClarity хранит ваши файлы." \
  "Nơi SpaceClarity lưu các tệp của bạn." \
  "SpaceClarity 保存文件的位置。"

!insertmacro SetupString StartTitle \
  "Your first scan" \
  "Votre première analyse" \
  "Sua primeira verificação" \
  "Первое сканирование" \
  "Lần quét đầu tiên" \
  "首次扫描"

!insertmacro SetupString StartInfo \
  "Open SpaceClarity from the desktop or Start menu and choose Scan My PC. Review the results before removing anything." \
  "Ouvrez SpaceClarity et choisissez Analyser mon PC. Vérifiez les résultats avant de supprimer des fichiers." \
  "Abra o SpaceClarity e escolha Verificar meu computador. Confira os resultados antes de excluir arquivos." \
  "Откройте SpaceClarity и выберите «Проверить компьютер». Изучите результаты перед удалением файлов." \
  "Mở SpaceClarity từ màn hình nền hoặc menu Bắt đầu rồi chọn Quét máy tính. Xem lại kết quả trước khi xóa." \
  "从桌面或开始菜单打开 SpaceClarity，选择扫描我的电脑。删除任何内容前，请先查看扫描结果。"

!insertmacro SetupString ProgramFolder \
  "Program folder" \
  "Dossier du programme" \
  "Pasta do programa" \
  "Папка программы" \
  "Thư mục chương trình" \
  "程序文件夹"

!insertmacro SetupString PersonalFiles \
  "Settings, history and reports" \
  "Paramètres, historique et rapports" \
  "Configurações, histórico e relatórios" \
  "Настройки, история и отчёты" \
  "Cài đặt, lịch sử và báo cáo" \
  "设置、历史记录和报告"

!insertmacro SetupString PersonalNote \
  "Each Windows account keeps its own files in its profile." \
  "Chaque compte Windows conserve ses fichiers dans son profil." \
  "Cada conta do Windows salva arquivos no próprio perfil." \
  "Файлы каждого пользователя хранятся в его профиле Windows." \
  "Tệp của từng tài khoản được lưu trong hồ sơ Windows riêng." \
  "各 Windows 账户的文件分别保存在自己的用户文件夹中。"

!insertmacro SetupString UninstallKeeps \
  "Removing SpaceClarity keeps your personal files." \
  "La désinstallation conserve vos fichiers personnels." \
  "Seus arquivos pessoais são mantidos após a remoção." \
  "При удалении SpaceClarity ваши файлы сохранятся." \
  "Các tệp cá nhân vẫn còn sau khi gỡ SpaceClarity." \
  "卸载 SpaceClarity 时会保留您的个人文件。"

!insertmacro SetupString ReviewTitle \
  "Review your choices" \
  "Vérifiez vos choix" \
  "Revise suas escolhas" \
  "Проверьте свой выбор" \
  "Xem lại lựa chọn" \
  "查看所选操作"

!insertmacro SetupString ConfirmVersion \
  "Confirm the version change." \
  "Confirmez le changement de version." \
  "Confirme a mudança de versão." \
  "Подтвердите смену версии." \
  "Xác nhận thay đổi phiên bản." \
  "确认版本变更。"

!insertmacro SetupString Package \
  "This package" \
  "Version proposée" \
  "Este pacote" \
  "Этот пакет" \
  "Gói cài đặt này" \
  "此安装包"

!insertmacro SetupString Changes \
  "Changes" \
  "Modifications" \
  "Alterações" \
  "Изменения" \
  "Thay đổi" \
  "更改内容"

!insertmacro SetupString PleaseWait \
  "Please wait while Setup checks the files." \
  "Veuillez patienter pendant la vérification des fichiers." \
  "Aguarde enquanto o instalador verifica os arquivos." \
  "Подождите, пока установщик проверит файлы." \
  "Vui lòng chờ trình cài đặt kiểm tra các tệp." \
  "安装程序正在检查文件，请稍候。"

!insertmacro SetupString UpdateInfo \
  "Update the program, languages and offline Help. Keep your settings, history and reports." \
  "Mettre à jour le programme, les langues et l’aide hors ligne. Conserver vos paramètres, votre historique et vos rapports." \
  "Atualizar o programa, os idiomas e a ajuda offline. Manter suas configurações, seu histórico e seus relatórios." \
  "Обновить программу, языковые файлы и автономную справку. Сохранить настройки, историю и отчёты." \
  "Cập nhật chương trình, các gói ngôn ngữ và tài liệu trợ giúp ngoại tuyến. Giữ lại cài đặt, lịch sử và báo cáo." \
  "更新程序、语言包和离线帮助。保留您的设置、历史记录和报告。"

!insertmacro SetupString CheckInfo \
  "Check the installed program, languages, Help and uninstaller. Nothing will be changed." \
  "Vérifier le programme, les langues, l’aide et le programme de désinstallation sans rien modifier." \
  "Verificar o programa, os idiomas, a ajuda e o desinstalador sem fazer alterações." \
  "Проверить программу, языковые файлы, справку и программу удаления без внесения изменений." \
  "Kiểm tra chương trình, các gói ngôn ngữ, tài liệu trợ giúp và trình gỡ cài đặt. Không thay đổi gì." \
  "检查已安装的程序、语言包、帮助和卸载程序。不更改任何内容。"

!insertmacro SetupString LinksInfo \
  "Restore the desktop and Start menu shortcuts after checking the program files." \
  "Vérifier les fichiers du programme, puis rétablir les raccourcis du Bureau et du menu Démarrer." \
  "Verificar os arquivos e restaurar os atalhos da área de trabalho e do menu Iniciar." \
  "Проверить файлы и восстановить ярлыки на рабочем столе и в меню «Пуск»." \
  "Khôi phục lối tắt trên màn hình nền và menu Bắt đầu sau khi kiểm tra các tệp chương trình." \
  "检查程序文件后，恢复桌面和开始菜单中的快捷方式。"

!insertmacro SetupString RemoveInfo \
  "Remove the program, Help and shortcuts. Keep your settings, history and reports." \
  "Supprimer le programme, l’aide et les raccourcis. Conserver vos paramètres, votre historique et vos rapports." \
  "Remover o programa, a ajuda e os atalhos. Manter suas configurações, seu histórico e seus relatórios." \
  "Удалить программу, справку и ярлыки. Сохранить настройки, историю и отчёты." \
  "Gỡ chương trình, tài liệu trợ giúp và lối tắt. Giữ lại cài đặt, lịch sử và báo cáo." \
  "删除程序、帮助和快捷方式。保留您的设置、历史记录和报告。"

!insertmacro SetupString RepairInfo \
  "Repair missing or changed files and restore shortcuts." \
  "Restaurer les fichiers manquants ou modifiés et rétablir les raccourcis." \
  "Reparar arquivos ausentes ou alterados e restaurar atalhos." \
  "Восстановить отсутствующие или изменённые файлы. Создать ярлыки заново." \
  "Khôi phục các tệp bị thiếu hoặc thay đổi và tạo lại lối tắt." \
  "修复缺失或已更改的文件，并恢复快捷方式。"

!insertmacro SetupString InstallInfo \
  "Install SpaceClarity and Help, verify the files and create desktop and Start menu shortcuts." \
  "Installer SpaceClarity et son aide, vérifier les fichiers et créer les raccourcis du Bureau et du menu Démarrer." \
  "Instalar o SpaceClarity e a ajuda, verificar os arquivos e criar atalhos na área de trabalho e no menu Iniciar." \
  "Установить SpaceClarity и справку, проверить файлы и создать ярлыки на рабочем столе и в меню «Пуск»." \
  "Cài SpaceClarity và tài liệu trợ giúp, xác minh tệp, tạo lối tắt trên màn hình nền và menu Bắt đầu." \
  "安装 SpaceClarity 和帮助，验证文件并在桌面和开始菜单中创建快捷方式。"

!insertmacro SetupString Updating \
  "Updating SpaceClarity" \
  "Mise à jour de SpaceClarity" \
  "Atualizando o SpaceClarity" \
  "Обновление SpaceClarity" \
  "Đang cập nhật SpaceClarity" \
  "正在更新 SpaceClarity"

!insertmacro SetupString Verifying \
  "Checking SpaceClarity" \
  "Vérification de SpaceClarity" \
  "Verificando o SpaceClarity" \
  "Проверка SpaceClarity" \
  "Đang kiểm tra SpaceClarity" \
  "正在检查 SpaceClarity"

!insertmacro SetupString Restoring \
  "Restoring shortcuts" \
  "Rétablissement des raccourcis" \
  "Restaurando atalhos" \
  "Восстановление ярлыков" \
  "Đang khôi phục lối tắt" \
  "正在恢复快捷方式"

!insertmacro SetupString Removing \
  "Removing SpaceClarity" \
  "Désinstallation de SpaceClarity" \
  "Removendo o SpaceClarity" \
  "Удаление SpaceClarity" \
  "Đang gỡ cài đặt SpaceClarity" \
  "正在卸载 SpaceClarity"

!insertmacro SetupString Repairing \
  "Repairing SpaceClarity" \
  "Réparation de SpaceClarity" \
  "Reparando o SpaceClarity" \
  "Восстановление SpaceClarity" \
  "Đang sửa chữa SpaceClarity" \
  "正在修复 SpaceClarity"

!insertmacro SetupString Installing \
  "Installing SpaceClarity" \
  "Installation de SpaceClarity" \
  "Instalando o SpaceClarity" \
  "Установка SpaceClarity" \
  "Đang cài đặt SpaceClarity" \
  "正在安装 SpaceClarity"

!insertmacro SetupString VerifyButton \
  "&Verify" \
  "&Vérifier" \
  "&Verificar" \
  "&Проверить" \
  "&Xác minh" \
  "验证(&V)"

!insertmacro SetupString RestoreButton \
  "&Restore" \
  "&Rétablir" \
  "&Restaurar" \
  "&Восстановить" \
  "&Khôi phục" \
  "恢复(&R)"

!insertmacro SetupString RemoveButton \
  "&Remove" \
  "&Désinstaller" \
  "&Remover" \
  "&Удалить" \
  "&Gỡ cài đặt" \
  "卸载(&U)"

!insertmacro SetupString RepairButton \
  "&Repair" \
  "&Réparer" \
  "&Reparar" \
  "&Исправить" \
  "&Sửa chữa" \
  "修复(&R)"

!insertmacro SetupString InstallButton \
  "&Install" \
  "&Installer" \
  "&Instalar" \
  "&Установить" \
  "&Cài đặt" \
  "安装(&I)"

!insertmacro SetupString RemoveConfirm \
  "Remove SpaceClarity from this computer and keep your settings and reports?" \
  "Désinstaller SpaceClarity de cet ordinateur et conserver vos paramètres et rapports?" \
  "Remover o SpaceClarity deste computador e manter suas configurações e seus relatórios?" \
  "Удалить SpaceClarity с этого компьютера и сохранить настройки и отчёты?" \
  "Gỡ SpaceClarity khỏi máy tính này và giữ lại cài đặt cùng báo cáo của bạn?" \
  "要从此电脑卸载 SpaceClarity 并保留您的设置和报告吗？"

!insertmacro SetupString ReviewNext \
  "Select Next to review the report." \
  "Cliquez sur Suivant pour consulter le rapport." \
  "Selecione Avançar para revisar o relatório." \
  "Нажмите «Далее», чтобы просмотреть отчёт." \
  "Chọn Tiến để xem báo cáo." \
  "选择下一步查看报告。"

!insertmacro SetupString Stopped \
  "Setup stopped" \
  "Installation interrompue" \
  "Instalação interrompida" \
  "Установка прервана" \
  "Đã dừng cài đặt" \
  "安装已停止"

!insertmacro SetupString SeeDetails \
  "Check the details below." \
  "Consultez les détails ci-dessous." \
  "Confira os detalhes abaixo." \
  "Сведения приведены ниже." \
  "Xem chi tiết bên dưới." \
  "请查看下方的详细信息。"

!insertmacro SetupString ReportTitle \
  "Review or copy your setup report." \
  "Consultez ou copiez le rapport d’installation." \
  "Revise ou copie o relatório de instalação." \
  "Просмотрите или скопируйте отчёт об установке." \
  "Xem hoặc sao chép báo cáo cài đặt." \
  "查看或复制安装报告。"

!insertmacro SetupString OpenOption \
  "&Open SpaceClarity" \
  "&Ouvrir SpaceClarity" \
  "&Abrir o SpaceClarity" \
  "&Открыть SpaceClarity" \
  "&Mở SpaceClarity" \
  "打开 SpaceClarity(&O)"

!insertmacro SetupString OpenFailed \
  "Setup finished, but Windows could not open SpaceClarity. Use the desktop or Start menu shortcut." \
  "L’installation est terminée, mais Windows n’a pas pu ouvrir SpaceClarity. Utilisez le raccourci du Bureau ou du menu Démarrer." \
  "A instalação terminou, mas o Windows não conseguiu abrir o SpaceClarity. Use o atalho da área de trabalho ou do menu Iniciar." \
  "Установка завершена, но Windows не удалось открыть SpaceClarity. Используйте ярлык на рабочем столе или в меню «Пуск»." \
  "Đã cài đặt xong nhưng Windows không mở được SpaceClarity. Hãy dùng lối tắt trên màn hình nền hoặc menu Bắt đầu." \
  "安装已完成，但 Windows 无法打开 SpaceClarity。请使用桌面或开始菜单中的快捷方式。"

!insertmacro SetupString VerifyOK \
  "Verification passed" \
  "Vérification réussie" \
  "Verificação bem-sucedida" \
  "Проверка пройдена" \
  "Xác minh thành công" \
  "验证通过"

!insertmacro SetupString VerifySummary \
  "The program, Help, languages and uninstaller match this package. File permissions passed the checks." \
  "Le programme, l’aide, les langues et le programme de désinstallation correspondent à cette version. Les autorisations des fichiers ont été vérifiées." \
  "O programa, a Ajuda, os idiomas e o desinstalador correspondem a este pacote. As permissões dos arquivos foram verificadas." \
  "Программа, справка, языковые файлы и программа удаления соответствуют этому пакету. Права доступа проверены." \
  "Chương trình, trợ giúp, các tệp ngôn ngữ và trình gỡ cài đặt đều khớp với gói này. Quyền truy cập tệp đã được kiểm tra." \
  "程序、帮助、语言文件和卸载程序均与此安装包一致。文件权限检查已通过。"

!insertmacro SetupString MismatchSummary \
  "Run this installer again and choose Repair program and Help to restore missing or changed files." \
  "Relancez le programme d’installation et choisissez Réparer le programme et l’aide pour restaurer les fichiers manquants ou modifiés." \
  "Execute o instalador novamente e escolha Reparar o programa e a ajuda para restaurar arquivos ausentes ou alterados." \
  "Снова запустите установщик и выберите «Восстановить программу и справку», чтобы восстановить отсутствующие или изменённые файлы." \
  "Chạy lại trình cài đặt và chọn Sửa chương trình và tài liệu trợ giúp để khôi phục các tệp bị thiếu hoặc thay đổi." \
  "请重新运行此安装程序，选择修复程序和帮助，恢复缺失或已更改的文件。"

!insertmacro SetupString LinksDone \
  "Shortcuts restored" \
  "Raccourcis rétablis" \
  "Atalhos restaurados" \
  "Ярлыки восстановлены" \
  "Đã khôi phục lối tắt" \
  "快捷方式已恢复"

!insertmacro SetupString LinksReceipt \
  "Desktop and Start menu shortcuts restored." \
  "Les raccourcis du Bureau et du menu Démarrer ont été rétablis." \
  "Atalhos da área de trabalho e do menu Iniciar restaurados." \
  "Ярлыки на рабочем столе и в меню «Пуск» восстановлены." \
  "Đã khôi phục lối tắt trên màn hình nền và menu Bắt đầu." \
  "已恢复桌面和开始菜单中的快捷方式。"

!insertmacro SetupString LinksSummary \
  "Open SpaceClarity from the desktop or Start menu. The Start menu also includes SpaceClarity Help." \
  "Ouvrez SpaceClarity depuis le Bureau ou le menu Démarrer. Vous trouverez aussi l’aide de SpaceClarity dans le menu Démarrer." \
  "Abra o SpaceClarity pela área de trabalho ou pelo menu Iniciar. A ajuda do SpaceClarity também está no menu Iniciar." \
  "Откройте SpaceClarity с рабочего стола или из меню «Пуск». В меню «Пуск» также есть справка SpaceClarity." \
  "Mở SpaceClarity từ màn hình nền hoặc menu Bắt đầu. Menu Bắt đầu cũng có mục Trợ giúp SpaceClarity." \
  "从桌面或开始菜单打开 SpaceClarity。开始菜单中还有 SpaceClarity 帮助。"

!insertmacro SetupString Conflict \
  "An unrelated shortcut was left in place." \
  "Un autre raccourci a été laissé intact." \
  "Um atalho que não pertence a esta instalação foi mantido." \
  "Ярлык другого приложения оставлен без изменений." \
  "Đã giữ nguyên một lối tắt không thuộc SpaceClarity." \
  "已保留一个与 SpaceClarity 无关的快捷方式。"

!insertmacro SetupString InstalledTitle \
  "SpaceClarity installed" \
  "SpaceClarity installé" \
  "SpaceClarity instalado" \
  "SpaceClarity установлена" \
  "Đã cài đặt SpaceClarity" \
  "SpaceClarity 已安装"

!insertmacro SetupString UpdatedTitle \
  "SpaceClarity updated" \
  "SpaceClarity mis à jour" \
  "SpaceClarity atualizado" \
  "SpaceClarity обновлена" \
  "Đã cập nhật SpaceClarity" \
  "SpaceClarity 已更新"

!insertmacro SetupString RepairDone \
  "Repair completed" \
  "Réparation terminée" \
  "Reparo concluído" \
  "Восстановление завершено" \
  "Đã sửa chữa xong" \
  "修复完成"

!insertmacro SetupString RepairSummary \
  "SpaceClarity and its offline Help have been checked." \
  "SpaceClarity et son aide hors ligne ont été vérifiés." \
  "O SpaceClarity e a ajuda offline foram verificados." \
  "Программа SpaceClarity и автономная справка проверены." \
  "Đã kiểm tra SpaceClarity và tài liệu trợ giúp ngoại tuyến." \
  "已检查 SpaceClarity 及其离线帮助。"

!insertmacro SetupString ReadyNow \
  "SpaceClarity is ready." \
  "SpaceClarity est prêt." \
  "O SpaceClarity está pronto." \
  "SpaceClarity готова к работе." \
  "SpaceClarity đã sẵn sàng." \
  "SpaceClarity 已准备就绪。"

!insertmacro SetupString FirstUse \
  "Choose Scan My PC to get started. Open Help for the offline guide." \
  "Choisissez Analyser mon PC pour commencer. Ouvrez l’aide pour consulter le guide hors ligne." \
  "Escolha Verificar meu computador para começar. Abra a ajuda para consultar o guia offline." \
  "Выберите «Проверить компьютер», чтобы начать. Откройте справку, чтобы прочитать автономное руководство." \
  "Chọn Quét máy tính để bắt đầu. Mở Trợ giúp để xem hướng dẫn ngoại tuyến." \
  "选择扫描我的电脑开始使用。打开帮助即可查看离线指南。"

!insertmacro SetupString Registered \
  "Registered in Installed apps." \
  "Ajouté à la liste des applications installées." \
  "Adicionado à lista de aplicativos instalados." \
  "Программа добавлена в список установленных приложений." \
  "Đã đăng ký trong danh sách ứng dụng đã cài đặt." \
  "已添加到已安装的应用列表。"

!insertmacro SetupString RemovedTitle \
  "SpaceClarity removed" \
  "SpaceClarity désinstallé" \
  "SpaceClarity removido" \
  "SpaceClarity удалена" \
  "Đã gỡ cài đặt SpaceClarity" \
  "SpaceClarity 已卸载"

!insertmacro SetupString RemovedReceipt \
  "Registration removed. Settings, history and reports kept." \
  "Inscription supprimée. Paramètres, historique et rapports conservés." \
  "Registro removido. Configurações, histórico e relatórios mantidos." \
  "Запись о программе удалена. Настройки, история и отчёты сохранены." \
  "Đã xóa mục đăng ký và giữ lại cài đặt, lịch sử cùng báo cáo." \
  "已取消注册，并保留设置、历史记录和报告。"

!insertmacro SetupString RemovedInfo \
  "Reinstall SpaceClarity to use your saved reports again." \
  "Réinstallez SpaceClarity pour retrouver vos rapports enregistrés." \
  "Reinstale o SpaceClarity para voltar a usar os relatórios salvos." \
  "Установите SpaceClarity снова, чтобы открыть сохранённые отчёты." \
  "Cài đặt lại SpaceClarity để dùng lại các báo cáo đã lưu." \
  "重新安装 SpaceClarity 即可再次使用已保存的报告。"

!insertmacro SetupString BeforeRemoval \
  "Check before removal" \
  "Avant la désinstallation" \
  "Verificação antes da remoção" \
  "Проверка перед удалением" \
  "Kiểm tra trước khi gỡ cài đặt" \
  "卸载前检查"

!insertmacro SetupString KeptTitle \
  "Files kept on this computer" \
  "Fichiers conservés sur cet ordinateur" \
  "Arquivos mantidos neste computador" \
  "На компьютере останутся" \
  "Các tệp giữ lại trên máy tính" \
  "保留在此电脑上的文件"

!insertmacro SetupString KeptInfo \
  "Setup keeps your settings, history, reports and any languages you added." \
  "Vos paramètres, votre historique, vos rapports et les langues ajoutées seront conservés." \
  "Suas configurações, seu histórico, seus relatórios e os idiomas adicionados serão mantidos." \
  "Ваши настройки, история, отчёты и добавленные языковые файлы сохранятся." \
  "Trình cài đặt giữ lại cài đặt, lịch sử, báo cáo và các gói ngôn ngữ bạn đã thêm." \
  "安装程序会保留您的设置、历史记录、报告和自行添加的语言包。"

!insertmacro SetupString CheckState \
  "Checking the installation…" \
  "Vérification de l’installation…" \
  "Verificando a instalação…" \
  "Проверка установки…" \
  "Đang kiểm tra bản cài đặt…" \
  "正在检查已安装的程序…"

!insertmacro SetupString Unpack \
  "Unpacking the program, Help and language files…" \
  "Extraction du programme, de l’aide et des fichiers de langue…" \
  "Extraindo o programa, a ajuda e os arquivos de idioma…" \
  "Распаковка программы, справки и языковых файлов…" \
  "Đang giải nén chương trình, tài liệu trợ giúp và tệp ngôn ngữ…" \
  "正在解压程序、帮助和语言文件…"

!insertmacro SetupString Applying \
  "Checking SHA-256 digests and applying the verified files…" \
  "Vérification des empreintes SHA-256 et installation des fichiers vérifiés…" \
  "Conferindo os hashes SHA-256 e instalando os arquivos verificados…" \
  "Проверка хешей SHA-256 и установка проверенных файлов…" \
  "Đang kiểm tra mã băm SHA-256 và cài các tệp đã xác minh…" \
  "正在检查 SHA-256 哈希值并安装已验证的文件…"

!insertmacro SetupString Registering \
  "Registering SpaceClarity in Installed apps…" \
  "Ajout de SpaceClarity à la liste des applications installées…" \
  "Adicionando o SpaceClarity à lista de aplicativos instalados…" \
  "Добавление SpaceClarity в список установленных приложений…" \
  "Đang đăng ký SpaceClarity trong danh sách ứng dụng đã cài đặt…" \
  "正在将 SpaceClarity 添加到已安装的应用列表…"

!insertmacro SetupString MakingLinks \
  "Creating desktop and Start menu shortcuts…" \
  "Création des raccourcis du Bureau et du menu Démarrer…" \
  "Criando atalhos na área de trabalho e no menu Iniciar…" \
  "Создание ярлыков на рабочем столе и в меню «Пуск»…" \
  "Đang tạo lối tắt trên màn hình nền và menu Bắt đầu…" \
  "正在桌面和开始菜单中创建快捷方式…"

!insertmacro SetupString DialogError \
  "Windows could not create the setup page." \
  "Windows n’a pas pu créer la page d’installation." \
  "O Windows não conseguiu criar a página de instalação." \
  "Windows не удалось создать страницу установки." \
  "Windows không thể tạo trang cài đặt." \
  "Windows 无法创建安装页面。"
