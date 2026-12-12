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

!insertmacro SetupString ChooseFolder \
  "Choose a new protected folder on a fixed drive, or reuse your previous SpaceClarity folder to keep any additional languages." \
  "Choisissez un nouveau dossier protégé sur un disque fixe, ou réutilisez votre ancien dossier SpaceClarity pour conserver vos langues supplémentaires." \
  "Escolha uma nova pasta protegida em um disco fixo ou use a pasta anterior do SpaceClarity para manter os idiomas adicionais." \
  "Выберите новую защищённую папку на локальном диске или прежнюю папку SpaceClarity, чтобы сохранить дополнительные языки." \
  "Chọn thư mục mới được bảo vệ trên ổ đĩa cố định hoặc dùng lại thư mục SpaceClarity cũ để giữ các ngôn ngữ bổ sung." \
  "在固定驱动器上选择新的受保护文件夹，或重新使用原 SpaceClarity 文件夹以保留其他语言文件。"

!insertmacro SetupString DesktopOption \
  "Desktop shortcut for all users" \
  "Raccourci sur le bureau de tous les utilisateurs" \
  "Atalho na área de trabalho para todos os usuários" \
  "Ярлык на рабочем столе для всех пользователей" \
  "Lối tắt trên màn hình cho mọi người dùng" \
  "为所有用户创建桌面快捷方式"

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

!insertmacro SetupString UpdateSubtitle \
  "Setup found an older installed version." \
  "Une version antérieure est installée." \
  "O instalador encontrou uma versão anterior." \
  "Обнаружена предыдущая версия программы." \
  "Đã tìm thấy phiên bản cũ hơn trên máy." \
  "检测到已安装旧版本。"

!insertmacro SetupString UpdateLocation \
  "The following installation will be updated. Your account’s settings and reports will be kept." \
  "L’installation suivante sera mise à jour. Les paramètres et les rapports de votre compte seront conservés." \
  "A instalação a seguir será atualizada. As configurações e os relatórios da sua conta serão mantidos." \
  "Программа в указанной папке будет обновлена. Настройки и отчёты вашей учётной записи сохранятся." \
  "Bản cài đặt sau sẽ được cập nhật. Các cài đặt và báo cáo của tài khoản sẽ được giữ lại." \
  "将更新以下安装。您账户的设置和报告会保留。"

!insertmacro SetupString UpdateButton \
  "Update" "Mettre à jour" "Atualizar" "Обновить" "Cập nhật" "更新"

!insertmacro SetupString FolderCheckFailed \
  "Setup could not verify the program folder." \
  "Le programme d’installation n’a pas pu vérifier le dossier de l’application." \
  "O instalador não conseguiu verificar a pasta do programa." \
  "Не удалось проверить папку программы." \
  "Không thể kiểm tra thư mục chương trình." \
  "安装程序无法验证程序文件夹。"

!insertmacro SetupString CheckFailed \
  "Setup could not complete its checks." \
  "Le programme d’installation n’a pas pu effectuer toutes les vérifications." \
  "O instalador não conseguiu concluir as verificações." \
  "Не удалось завершить проверки." \
  "Không thể hoàn tất quá trình kiểm tra." \
  "安装程序未能完成检查。"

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

!insertmacro SetupString RegisteredFolder \
  "Use the registered SpaceClarity installation folder." \
  "Utilisez le dossier d’installation enregistré de SpaceClarity." \
  "Use a pasta de instalação registrada do SpaceClarity." \
  "Используйте зарегистрированную папку установки SpaceClarity." \
  "Hãy dùng thư mục cài đặt SpaceClarity đã đăng ký." \
  "请使用已注册的 SpaceClarity 安装文件夹。"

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
  "Could not create the desktop shortcut." \
  "Impossible de créer le raccourci sur le bureau." \
  "Não foi possível criar o atalho na área de trabalho." \
  "Не удалось создать ярлык на рабочем столе." \
  "Không thể tạo lối tắt trên màn hình." \
  "无法创建桌面快捷方式。"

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
  "Move this item elsewhere before reinstalling. Only Data and Languages can remain in the program folder." \
  "Déplacez cet élément avant la réinstallation. Seuls les dossiers Data et Languages peuvent rester dans le dossier du programme." \
  "Mova este item antes de reinstalar. Somente as pastas Data e Languages podem permanecer na pasta do programa." \
  "Переместите этот объект перед повторной установкой. В папке программы можно оставить только Data и Languages." \
  "Di chuyển mục này trước khi cài đặt lại. Chỉ được giữ hai thư mục Data và Languages trong thư mục chương trình." \
  "重新安装前请移走此项。程序文件夹中只能保留 Data 和 Languages 文件夹。"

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
