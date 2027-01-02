# 更新内容（简体中文）

The lines of What's new in Simplified Chinese. Write the Chinese under its
English line, indented by two spaces, as plain text on one line: no `**`,
backticks or links, no full stop, and at most 48 characters. Leave the English
line as it is; the apps find the Chinese by it. A line without Chinese shows
in English. Names of features and settings are the ones the app shows in
Chinese ([docs/translating.md](translating.md)). The whole entry behind a
line is in [CHANGELOG.md](../CHANGELOG.md).

`python .github/scripts/whats_new_zh.py --update` adds the lines that are
missing.

## 0.1.9

### New

- Play over your PC's picture
  在电脑画面上直接使用手柄玩游戏
- Move the Gamepad's buttons where you want them
  手柄按键可自由移动、缩放和隐藏
- Games make the phone rumble
  游戏振动时手机也会振动
- Set your PC's brightness from the phone
  可在手机上调节电脑屏幕的亮度
- Answer administrator prompts from the phone
  可在手机上回应 Windows 的管理员提示
- The phone's screen and app windows come back by themselves
  连接短暂中断后，手机屏幕和应用窗口会自动恢复
- A real mouse in the phone's apps
  在手机应用中使用真正的鼠标
- Continue what's open on the phone
  在电脑上接着使用手机上打开的应用
- Open a group of apps with one click
  一次点击即可打开一组手机应用
- Your own shortcuts for the phone's buttons
  可为手机的返回、主屏幕等按键设置自己的快捷键
- Your phone's own desktop in a window (trial)
  在窗口中显示手机自带的桌面（试用）
- One pointer for two computers
  两台电脑共用一个指针
- Keep the mouse on this PC
  可让鼠标留在这台电脑上
- The phone's Features guide
  手机功能指南新增手柄、管理员提示和主屏幕小组件的说明
- Keys on that PC
  从 Mac 控制电脑时，按键可按电脑键盘的位置排列
- Pop-ups that stay
  通知弹窗可以停留在屏幕上，直到你关闭
- Clear your phone's notifications from the tray
  从托盘图标清除手机通知
- Your phone's notifications in the KDE widget
  在 KDE 小部件中查看和清除手机通知
- Messages has all your conversations, and searches all your texts
  “消息”包含所有对话，并可搜索全部短信
- Set up your phone as a microphone for Windows apps
  可将手机设置为 Windows 应用的麦克风
- The phone's microphone starts when an app opens it
  电脑应用打开麦克风时，手机麦克风自动启动
- Skip in a track with the mouse wheel over the media tray icon
  在媒体托盘图标上滚动滚轮即可快进快退
- Home-screen widgets with the app's colors and the buttons you pick
  手机主屏幕小组件可跟随应用颜色，按钮也可自选
- Restart your PC from the phone's home screen
  从手机主屏幕重启电脑
- Elevated starts through Shevery too
  Elevated 现在也可以通过 Shevery 启动
- Get back the space of phone files you opened in File Explorer
  可释放在文件资源管理器中打开过的手机文件所占的空间
- Choose the folder your phones show in on Linux
  在 Linux 上可选择手机文件夹的显示位置
- Lists of adb commands
  可将多条 adb 命令保存为列表，依次运行
- Shortcuts for saved adb commands
  已保存的 adb 命令和列表可设快捷键
- Connect adb from the adb page
  可在 adb 页面通过 Wi-Fi 连接和配对 adb
- The adb page finds file names the phone may not take
  adb 页面会在复制前列出手机可能不接受的文件名
- Install NectarLink on Windows without an administrator
  在 Windows 上无需管理员即可安装 NectarLink
- A new version that doesn't run on your PC goes back by itself
  新版本在你的电脑上无法运行时，会自动退回旧版本
- See how the last update went
  可以查看上次更新的结果
- Set a network to Private from the pairing screen
  可在配对界面将网络设为“专用”
- The clipboard syncs in the background on GNOME with Wayland
  在使用 Wayland 的 GNOME 上，剪贴板可在后台同步
- Your desktop's own title bar on Linux
  在 Linux 上可使用桌面自带的标题栏
- Connection Doctor says when macOS doesn't let NectarLink find devices on your network
  macOS 不允许 NectarLink 查找网络设备时，连接诊断会指出
- Connect a phone and PC over Bluetooth only
  可让手机和电脑仅通过蓝牙连接
- Other programs can show a status in Nectar Island
  其他程序可以在 Nectar Island 中显示状态
- Tap on the PC's picture on Hyprland, Sway and niri
  在 Hyprland、Sway 和 niri 上可以直接点按电脑画面
- Choose the shared screens again on Linux
  Linux 上可以重新选择共享的屏幕

### Changed

- Tools that use the local API ask you first
  使用本地自动化 API 的工具会先询问你
- While a Mac's mouse is on another device, its cursor waits at the right edge of the screen
  Mac 的鼠标在其他设备上时，指针停在屏幕右边缘
- The extra monitor goes when nobody looks at it
  没人看时，额外的显示器会自动关闭
- Files you downloaded from the phone's folder in File Explorer stay on the PC
  从手机文件夹下载的文件，在关闭或取消配对手机后会保留
- Updates come from nectarlink.org first
  更新会优先从 nectarlink.org 获取，其次是 GitHub
- An update is tried on your PC before it's installed
  在 Windows 上，更新会先在你的电脑上试运行，然后才安装
- Updates on Windows are done by a small program of their own
  Windows 上的更新由一个独立的小程序完成
- Going back to an older version is safe from this one on
  从此版本开始，可以安全地退回旧版本
- The daily count also says whether an update of the PC app worked
  每日计数还会说明电脑应用的更新是否成功
- Crash reports from Windows also say where the thread began
  Windows 的崩溃报告还会说明线程从哪里开始
- The skip buttons in Now playing go as far as you set
  “正在播放”的快进快退时长可自行设置
- Keys that would come more than 2 seconds late aren't typed any more
  连接卡顿时，迟到 2 秒以上的按键不再输入到旁边的设备
- The KDE widget on the desktop can be smaller
  桌面上的 KDE 小部件可以缩得更小
- The questions about a star on GitHub and about Discord show only on Home
  关于 GitHub 点星和 Discord 的提示只在首页显示
- The webcam and phone unlock also work in a folder you chose for NectarLink on Windows
  NectarLink 装在自选文件夹时，也可设置摄像头和手机解锁
- What you did with conversations and what AI agents did is encrypted on the PC
  电脑上的对话标记和 AI 代理活动现已加密
- Settings' search shows only what's there
  设置搜索只显示当前系统和设备上实际有的选项

### Fixed

- Show in folder on Android opens the received folder directly
  Android 上的“在文件夹中显示”直接打开收到的文件夹
- Clicking twice for a file picker no longer closes the PC app on Windows
  在 Windows 上连点两次打开文件选择器时，电脑端不再崩溃
- A video on the Photos page has its sound while the phone is this PC's speaker
  手机作为电脑扬声器时，照片页面的视频也有声音
- Phone as speaker no longer silences the PC over Bluetooth
  仅用蓝牙连接时，“手机作为扬声器”不再让电脑没有声音
- The switch between Photos and Files slides like the others
  “照片”与“文件”的切换开关现在也会平滑滑动
- Instant is instant at the top and bottom edges too
  边缘延迟选“即时”时，在屏幕上下边缘也会立即过去
- Control PC no longer says that sharing failed while the PC still asks
  电脑仍在询问时，“控制电脑”不再提示共享失败
- Messages at the bottom of Control PC and Webcam
  “控制电脑”和摄像头页面底部的消息不再被导航按钮挡住
- The app no longer stays sideways after the Gamepad
  使用手柄后，应用不再一直停留在横屏
- The Gamepad's A button looks like the others
  手柄的 A 键与其他按键外观一致
- Opening an app on the phone while its window is open on the PC
  应用在电脑窗口中打开时，在手机上打开会接着刚才的位置
- When the phone can't open an app in a window
  手机无法在窗口中打开应用时，窗口会一直显示原因
- An app that allows only one copy goes back to the phone when its window closes
  只允许运行一份的应用，在窗口关闭后会回到手机上
- After you pull the cable, an app you have open on the phone stays there
  拔掉数据线后，手机上正在使用的应用会留在手机上
- App windows start over faster
  应用窗口重新启动更快
- Stopping one thing leaves the other alone
  停止查看电脑屏幕时，手机声音仍在电脑上播放
- A PC can mirror the phone while another device asks to see its screen
  其他设备请求查看手机屏幕时，电脑仍可镜像手机
- A PC that starts playing the phone's sound
  电脑播放手机声音时，不再中断其他设备对屏幕的查看
- The phone says that its screen was seen only when something was sent
  只有真正发送过画面，手机才会提示屏幕被查看过
- A PC that can't show its screen says why
  电脑无法显示屏幕时会说明原因
- Linux and Mac: recordings over 13 hours show their whole length
  Linux 和 Mac：超过 13 小时的录制会显示完整时长
- The mouse and keyboard come back when NectarLink hangs on Windows
  NectarLink 在 Windows 上卡住时，鼠标和键盘会自动恢复
- Another PC's mouse reaches every monitor on GNOME and KDE Plasma with Wayland
  另一台电脑的鼠标可到达 GNOME 和 KDE（Wayland）的所有显示器
- NectarLink no longer holds up everything else on Linux
  Linux 桌面询问是否允许控制时，NectarLink 不再卡住
- The phone's microphone waits when VB-CABLE goes away during a call
  通话中 VB-CABLE 消失时，手机麦克风会等待它恢复
- An update puts the new webcam in place without restarting the PC
  更新后无需重启电脑即可使用新的摄像头
- A phone you start as the webcam by hand takes over
  手动启动的手机摄像头优先于仅因应用而被询问的手机
- A phone that takes over as the webcam from a window or a video file shows on the PC
  手机接替窗口或视频作为摄像头时，电脑会显示并可停止
- The virtual camera stays in other apps when you cancel removing it
  取消移除虚拟摄像头后，其他应用仍可使用它
- The phone's camera comes back in a call after a lost connection
  连接短暂中断后，由应用启动的手机摄像头和麦克风会自动恢复
- When another phone is already the webcam or microphone, the phone says so
  电脑正在使用另一部手机的摄像头或麦克风时，手机会说明
- The webcam's picture stays on Home when you switch phones
  以窗口或视频作为摄像头时，切换手机后首页仍显示画面
- Photos you look at on the PC no longer show up in the phone's chat
  在电脑上查看的照片不再显示为你在手机聊天中发送的
- Ask on phone opens the phone's settings at the right switch
  “在手机上请求”会直接打开对应的开关
- A request and a chat note that wait together keep their own notifications
  同时等待的请求和聊天消息各有自己的通知
- A chat notification on the phone follows when the note is changed or deleted
  聊天消息被修改或删除后，手机上的通知会随之更新
- A notification that stays up for days keeps its picture
  停留数天的通知不再丢失图片
- The apps of a phone you unpaired leave Settings › Notifications
  取消配对的手机的应用会从“设置 › 通知”中移除
- The same words written again in a chat app show up again
  对方在聊天应用中再次发送相同内容时会再次显示
- A number saved without its country
  未带国家代码保存的号码不再打开其他联系人的对话
- A text to someone you last wrote to long ago
  给很久没联系的人发短信时，会接着原来的对话
- The number of new messages is the same everywhere
  新消息的数量在各处保持一致
- When phone rings and When call ends run once for each call
  “手机响铃时”和“通话结束时”每次通话只运行一次
- Mac: a reply you type in a pop-up from before NectarLink was restarted isn't sent
  Mac：重启前留下的弹窗中输入的回复不会发送，并会提示
- A reply that doesn't reach the phone is no longer lost
  没有送达手机的回复不再丢失，原文可以复制
- Files you send while another one is paused
  暂停一个文件的传输后，之后发送的文件会立即传输
- Files that wait to be sent and change meanwhile
  等待发送的文件发生更改时，不再显示为已取消
- A paused transfer stays paused when NectarLink restarts
  暂停的传输在 NectarLink 重启后仍保持暂停
- A paused transfer isn't lost
  手机重装 NectarLink 并重新配对后，暂停的传输不会丢失
- A file you save from the PC waits when the phone leaves the Wi-Fi
  手机离开 Wi-Fi 时，正在保存的电脑文件会等待，恢复后继续
- Saving files from the phone goes on after the connection drops
  连接断开后，从手机保存的文件会从断开处继续；空间不够时会提前提示
- nectarlink storage get
  新文件完整下载前，保留原有文件
- A cable you plug in is used even when it answers late
  插入的数据线即使响应较慢，也会改用它连接
- When you pull the cable away from home in the middle of a file
  在外拔掉数据线后，文件剩余部分不再通过移动数据发送
- Renaming a file in the phone's folder in File Explorer
  在文件资源管理器中重命名手机文件时，不再重新下载和发送
- A document from the phone's folder that you save while NectarLink is closed
  NectarLink 关闭时保存的手机文档会替换手机上的原文件
- Lines that a program adds to a file from the phone's folder reach the phone
  程序在手机文件末尾添加的内容会同步到手机
- A folder with folders in it goes at once when you delete it in the phone's folder in File Explorer
  在文件资源管理器中删除含子文件夹的手机文件夹时，会一次删除
- A folder of the phone's that another program deletes without looking inside
  其他程序未查看内容就删除的手机文件夹会连同文件恢复
- Hidden files go back to the phone with a restored folder
  重启 NectarLink 后，恢复文件夹时隐藏文件也会回到手机上
- Files you downloaded from the phone's folder stay on the PC when its SD card is out
  取出手机的 SD 卡后，已下载到电脑的文件会保留
- Folder sync stops when the phone's SD card is pulled out
  取出手机的 SD 卡后，文件夹同步会停止
- Folder sync leaves the PC's disk alone while the phone it syncs with is away
  要同步的手机不在时，文件夹同步不再反复读取电脑硬盘
- A file you had in a folder you picked on the phone no longer stays hidden
  保存到手机所选文件夹中途中断时，旧文件不再被隐藏
- Photo backup fetches a photo again that the PC couldn't save at that moment
  照片备份会重新获取电脑当时无法保存的照片
- Photo backup goes on past a video that doesn't fit on the drive
  照片备份遇到放不下的视频时，会继续备份较小的项目和新照片
- The PC app no longer stutters while photo backup copies to a slow disk
  照片备份写入慢速硬盘时，电脑应用不再卡顿
- Files on the PC keeps up while many files arrive in the folder you have open
  手机文件夹不断收到文件时，电脑上的列表会持续更新
- Folders with tens of thousands of files open faster
  含数万个文件的手机文件夹打开更快
- Linux: file managers show the phone's real free space
  Linux：文件管理器会显示手机的实际可用空间
- Linux: removing a folder with many photos
  Linux：删除有大量照片的文件夹时，其他文件夹不再等待
- Linux: Settings and Open say when fuse3 is missing
  Linux：缺少 fuse3 时，设置和“打开”会给出提示
- A double click on Run on the adb page runs the command once
  在 adb 页面双击“运行”时，命令只运行一次
- NectarLink looks about every 15 minutes whether its connection still runs on the phone
  NectarLink 会定期检查手机上的连接，被关闭时重新启动
- Stop in Android's list of active apps also works on phones that note it late
  在记录较慢的手机上，Android 活动应用列表中的“停止”也有效
- Quit on the phone ends the connection at once
  在手机上选择“退出”会立即断开连接
- Opening NectarLink from Recents
  从最近任务打开时显示首页，而不是之前通知打开的页面
- A home-screen widget only ever acts on the PC you picked for it
  主屏幕小组件只操作你选定的电脑，重新配对后仍跟随它
- The Power menu of the phone's widgets
  手机小组件的电源菜单可滚动，并会提示 NectarLink 已关闭
- A pairing that worked on the PC no longer shows as failed on the phone
  电脑上已成功的配对不会再在手机上显示为失败
- Two PCs with a copy of the same Windows both stay paired with your phone
  使用同一 Windows 副本的两台电脑可以同时保持配对
- A phone you pair again keeps the choices for its app windows, its texts backup and its shortcuts
  重新配对的手机会保留应用窗口选项、短信备份和快捷方式
- Connection Doctor on Linux says when the firewall is open for home networks only
  Linux 上的连接诊断会说明防火墙是否只对家庭网络开放
- NectarLink's firewall rules on Linux go before ones that deny
  Linux 上，NectarLink 的防火墙规则会排在拒绝规则之前
- Turning off Unlock this PC with the phone in one Windows account
  在一个 Windows 账户中关闭手机解锁，不再影响其他账户
- After too many tries to unlock the PC, the phone says to wait
  解锁尝试次数过多时，手机会提示等待
- "Allow once?" on the phone comes up once
  电脑重新连接后，手机不再重复询问“允许一次”
- Turning on the PC's Bluetooth from the phone
  从手机打开电脑的蓝牙时，触控板等操作不再需要等待
- Setup on Windows opens in the middle of the screen
  Windows 安装程序在屏幕中央打开，按钮文字更清晰
- Only one setup runs at a time on Windows
  Windows 上同一时间只会运行一个安装程序
- An update that was cut off goes back to the version you had
  更新中断且新程序被杀毒软件移走时，会恢复到原来的版本
- An automatic update no longer waits for days while files are copied in the phone's folder
  在手机文件夹中复制文件时，自动更新不再等待多日
- An automatic update waits while you play with the phone as gamepad
  用手机当手柄玩游戏时，自动更新会等待
- Uninstalling on Windows says when the drive is too full for it
  在 Windows 上卸载时，如果磁盘空间不足，会给出提示
- Going back to an older version keeps the settings it doesn't know
  退回旧版本时，会保留它不认识的设置，再次更新后即可恢复
- Importing settings no longer turns on Phone as speaker
  导入设置不再开启“手机作为扬声器”
- Uninstalling NectarLink with a very full phone's folder
  手机文件夹很满时卸载并重新安装，重启后不再缺少文件
- Cut-off texts on the PC's Home
  电脑首页上的文字不再被截断
- Unlocking works on the phone's hotspot
  电脑连接手机热点时，可稳定用手机解锁
- A PC connected through Wireless debugging can tap on NectarLink's own screens again
  通过无线调试连接的电脑可以重新操作 NectarLink 自己的界面
- On Linux, the PC goes quiet while your phone plays its sound
  在 Linux 上，手机播放电脑声音时电脑会静音
- The PC stays quiet while your phone plays its sound
  手机播放电脑声音时，电脑扬声器不再重新出声
- The PC's log says where the window is stuck
  窗口停止响应时，日志会记录卡在哪里
- The phone's microphone and camera start sooner for an app on the PC
  电脑应用打开时，手机麦克风和摄像头启动更快
- One notification for a call on the PC
  通话时电脑上只显示一个通知
- The New label stands out in every theme
  “新”标签在每种主题中都更醒目
- A song your PC plays is listed once
  电脑正在播放的歌曲只会显示一次
- GNOME shows the icon of the phone's app on its notifications
  GNOME 的通知显示手机应用自己的图标
- Nectar Island shows the notification that just came
  Nectar Island 只显示刚收到的通知，不再弹出旧通知
- Your own message no longer comes back as a notification
  自己发出的消息不会再作为通知弹出
- Smaller fixes by @UnnamedPeople-Chin
  @UnnamedPeople-Chin 的几处小修复
- Persian and Arabic texts on the PC use their own font, Vazirmatn, in every language of the app
  电脑上的波斯语和阿拉伯语文字始终使用 Vazirmatn 字体
- In Persian and Arabic, letters are no longer cut off below while you type on the PC
  使用波斯语或阿拉伯语输入时，字母下方不再被截断
- Arabic and Persian: headings on Apps and Calls
  阿拉伯语和波斯语：标题和空文本框中的光标位于右侧
- Nectar Island's menu no longer has a square shadow on Windows
  Windows 上 Nectar Island 的菜单不再有方形阴影
- Setup on the phone says how Elevated was really started
  手机设置的最后一页会显示 Elevated 的实际启动方式
- On Plasma, the app takes its colors from Plasma's default wallpaper too
  在 Plasma 上，应用也会从默认壁纸取色
- A floating window on niri keeps the shape of the picture
  niri 上的浮动窗口在调整大小时保持画面比例
- With two windows of the same name on Hyprland
  Hyprland 上有两个同名窗口时，不再调整错误的窗口
- The tray menu on Linux keeps the _ in a phone's name
  Linux 托盘菜单不再丢失手机名称中的下划线
- This PC's key says when you have to make a wallet or keyring first
  需要先创建钱包或密钥环时，“这台电脑的密钥”会提示
- Show desktop and F11 from a phone work on a Mac
  从手机使用“显示桌面”和 F11 在 Mac 上有效
- Deck uses a Mac's words on a Mac
  Deck 在 Mac 上使用 Mac 的说法
- Shortcuts can be recorded with a Greek, Cyrillic or Arabic keyboard layout
  使用希腊、西里尔或阿拉伯键盘布局时也能录制快捷键

## 0.1.8

### New

- See another PC's screen on this one
  可在这台电脑上查看另一台电脑的屏幕
- Make Control PC your own
  自定义“控制电脑”
- Share a Wi-Fi network between your phone and PC
  在手机和电脑之间共享 Wi-Fi 网络
- Paste files and pictures into Chat
  可在聊天中粘贴文件和图片，确认后再发送
- Choose what each PC can use on your phone
  可为每台电脑分别设置能使用手机上的哪些内容
- Pin your phone's screen to the taskbar
  将手机屏幕固定到任务栏
- Use a laptop as one more monitor for your PC
  把笔记本电脑用作 PC 的另一台显示器
- See and use one of your phones on another phone or tablet
  在一部手机或平板上查看并使用你的另一部手机
- Several devices around your monitors
  显示器周围可以放置多台设备
- A Mac's mouse and keyboard can go over to a PC or phone beside it
  Mac 的鼠标和键盘可移到旁边的电脑或手机上使用
- NectarLink in Persian
  新增波斯语界面
- Copy the phone app's settings to another phone
  可将手机应用的设置复制到另一部手机
- NectarLink asks once whether Enter should send
  首次按 Enter 时会询问是否发送消息
- Persian and Arabic have a font of their own
  波斯语和阿拉伯语使用专门的 Vazirmatn 字体
- A speaker of its own for calls
  通话可使用单独的扬声器
- Battery levels in the tray menu
  在托盘菜单中查看设备电量和充电状态
- Skip back and forward from the tray icon
  通过托盘图标快退和快进
- Hold keys down on your PC from the phone
  在手机上按住电脑的按键
- Run adb commands on the phone you picked, from the PC
  可在电脑上对所选手机运行 adb 命令，默认关闭
- Track an adb command's progress
  可以查看 adb 命令的进度
- Your phone's battery and what's playing in your own desktop panel
  在你自己的桌面面板中显示手机电量和正在播放的内容
- Elevated can stay on when the Wi-Fi drops
  Wi-Fi 断开时，Elevated 可以保持开启
- Start with an empty history
  每次启动时清空历史记录
- Encrypt this PC's key with your keyring on Linux
  在 Linux 上，可用你的密钥环加密这台电脑的密钥
- No double notifications from apps that are open on your PC too
  电脑上已打开的应用不再重复弹出通知
- A to-do list on the Desk clock
  桌面时钟新增待办清单，可按时提醒
- Ring, notification and alarm volume and automatic brightness from the PC
  可在电脑上调节手机的铃声、通知和闹钟音量，并切换自动亮度
- Put pinned apps in your own order
  可自由调整已固定应用的顺序
- Hide an app on all your phones at once
  可在所有手机上同时隐藏同一个应用
- The same pinned apps on all your phones
  可让所有手机固定相同的应用，顺序也一致
- Write chat notes while your other device is away
  另一台设备未连接时也能写聊天消息，连接后自动发出
- See the files that wait in the chat, and cancel them there
  在聊天中查看等待发送的文件，并可直接取消
- Copy a chat note with one tap
  轻点一下即可复制聊天消息
- Hidden and turned-off apps have groups of their own
  已隐藏和已停用的应用现在各自单独分组
- Pick your PC's sound output on the phone, and set each one's volume
  可在手机上选择电脑的声音输出设备，并分别调节各自的音量
- See the battery of every connected device
  可查看每台已连接设备的电量
- Back up a phone's contacts
  可将手机联系人备份到电脑
- Shortcuts for the phone beside your PC
  新增快捷键，用于操控电脑旁的手机
- Type on the PC beside yours in its own keyboard language
  在旁边的电脑上打字时，使用那台电脑的键盘语言
- Pick which key is which on a Mac beside your PC
  可选择 Ctrl、Win 和 Alt 在旁边的 Mac 上对应哪个键
- The laser dot shows on Hyprland, KDE Plasma, Sway and Niri
  激光点现可在 Hyprland、KDE Plasma、Sway 和 Niri 上显示
- Ask the phone to share its files, from the PC
  可在电脑上请求手机共享文件
- The phone's camera starts when an app opens NectarLink Webcam
  电脑应用打开 NectarLink Webcam 时，手机相机自动启动
- Use NectarLink's own screens from the PC when the phone's screen is broken
  手机屏幕损坏时，可在电脑上操作 NectarLink 自身的界面
- Elevated works when Shizuku was started with root
  以 Root 启动 Shizuku 时，Elevated 也能正常使用
- Turn off other devices' battery alerts on the phone
  可在手机上关闭其他设备的电量提醒
- A Touchpad tile for Deck
  Deck 新增触控板磁贴，点按即可在手机上打开小触控板
- Read a whole clip on the Shelf
  Shelf 中显示不全的内容可就地展开，粘贴前先看全文
- Choose which folders AI agents can send files from
  可选择 AI 智能体能从哪些文件夹发送文件
- Left to right with Arabic and Persian
  阿拉伯语和波斯语界面也可从左到右排列
- What's new is in Simplified Chinese
  更新内容支持简体中文
- Setup on the phone moves on by itself
  在手机上设置时，允许权限后会自动进入下一步
- Answer, silence or decline a ringing call from Home and Calls
  可在首页和通话页接听、拒接来电或关闭铃声
- Animations move at your screen's refresh rate
  动画跟随屏幕刷新率，更加流畅
- Choose what to share while you set up
  首次设置时就能选择要共享的内容
- Smaller phone updates
  手机更新包体积减小约一半
- The Timeline and Clipboard history have pages of their own on the phone
  手机上的 Timeline 和剪贴板历史记录有了各自的页面
- Swipe back on the phone to see where you're going
  在手机上返回时，可预览即将回到的页面
- Make your own Automations
  可创建自己的自动化
- Limit an AI agent to the devices you choose
  可限定 AI 智能体能使用的设备
- Hide pages from the sidebar
  可在侧边栏中隐藏页面
- Choose the folder for received files on the phone
  可在手机上选择收到的文件的保存文件夹，也支持 SD 卡
- Reduce motion inside NectarLink
  可单独为 NectarLink 减弱动态效果
- Hide the tray icon
  可隐藏托盘图标
- Move an app's voice chat to your PC
  可将手机应用的语音聊天转到电脑上
- Open a text or call from the notification list in NectarLink
  点击通知列表中的短信或来电，可直接在 NectarLink 中打开
- Your PC's mouse and keyboard can go over to a Mac
  电脑的鼠标和键盘可移到旁边的 Mac 上使用
- Reorder the page buttons in the sidebar
  可调整侧边栏页面按钮的顺序
- Use a controller attached to your phone on the PC, and hide on-screen controls
  连接到手机的手柄可用于操控电脑，还可隐藏屏幕控件
- Bring NectarLink back if your phone closes it in the background
  NectarLink 被手机后台关闭后可自动恢复运行
- Drag with the left mouse button to scroll the phone's screen
  按住鼠标左键拖动，即可滚动手机屏幕
- Choose how long to push against the screen edge before the mouse moves over
  可设置鼠标顶住屏幕边缘多久后移到另一设备
- Choose where along the screen edge the mouse crosses to a device beside this PC
  可选择鼠标从屏幕边缘的哪一段移到旁边的设备
- Rotate photos in the PC photo viewer
  电脑上查看照片时可旋转
- A right-click menu on Nectar Island
  Nectar Island 新增右键菜单
- Images you copy on your phone sync to your PC automatically
  在手机上复制的图片会自动同步到电脑
- Pause phone media when its sound stops playing on the PC
  手机声音停止在电脑上播放时，自动暂停手机媒体
- Ignore patterns and dotfile control for synced folders
  同步文件夹支持忽略规则，并可选择是否包含点文件
- Pending sends move to the top-right sync icon, with an offline retry limit
  等待发送的内容移至右上角同步图标，可设置离线重试时限
- Send a Shelf clip to any device from a pinned Send button or per-device drop zones
  Shelf 中的内容可通过发送按钮或拖放发送到任意设备
- Double-click a Shelf clip to paste it straight into the active window
  双击 Shelf 中的内容，即可粘贴到当前窗口
- Save copied images on your phone
  从电脑复制的图片可保存到手机
- See what's waiting on the app's icon
  应用图标上会显示未读短信和未接来电提醒
- See your PC's webcam on your phone
  可在手机上查看电脑摄像头的画面
- Start the webcam and switch its source from Home
  可在首页启动摄像头并切换画面来源
- Share folders and text by QR code
  可通过二维码分享文件夹和文本
- Drag files and folders out of the phone's Files view
  可从手机的文件视图中直接拖出文件和文件夹
- Share the PC's screen to the phone at 1440p and 90 fps
  在手机上查看电脑屏幕时，支持 1440p 和 90 fps
- Reorder pinned clips in every Shelf filter
  在 Shelf 的各个筛选视图中都能调整已固定内容的顺序
- Collapse and expand the Shelf's Pinned section
  Shelf 的“已固定”区域可折叠和展开
- Hide apps from the Apps page
  可在“应用”页面中隐藏不想看到的应用
- Incognito for a while
  无痕模式可设置时长，到时自动关闭
- Export and import your settings
  可导出和导入设置
- Another PC's mouse reaches all of a PC's monitors
  另一台电脑的鼠标可移到电脑的所有显示器上
- Phone as microphone on Home
  可在首页开启或停止“手机作为麦克风”
- The player's icon and the song's cover in your Discord status
  Discord 状态显示播放器图标，并可显示歌曲封面
- The phone app lists what it's made with
  手机应用新增许可证页面，列出所用的软件及其许可
- Play the phone's videos in Photos
  在照片查看器中直接播放手机里的视频，无需先复制
- An Update button at the top of the PC app
  有新版本时，电脑应用顶部会显示“更新”按钮
- Open a received file from its notification
  在手机通知中直接打开收到的文件
- A widget for KDE Plasma 6
  KDE Plasma 6 小部件：查看手机电量、响铃、发送剪贴板和文件

### Changed

- Smooth animations across the PC app
  电脑应用有了连贯的动画；开启减少动态效果、节能模式或使用远程桌面时，仅淡入淡出
- One line at the top of the PC app
  电脑应用的顶部合并为一行，页面空间更大
- Apps and Deck are easier to tell apart
  “应用”和“Deck”换了新图标，更好区分
- A PC you pair from now on asks on the phone
  新配对的电脑查看手机屏幕前会先在手机上询问
- The phone's gamepad is redesigned
  手机手柄界面全新设计
- Files go faster over Wi-Fi
  通过 Wi-Fi 传输文件更快
- Updates still arrive when GitHub can't be reached
  无法访问 GitHub 时，仍可从备用地址获取更新
- Set up Elevated with a USB cable
  可以用 USB 数据线设置 Elevated
- The phone says who sees its screen, and since when
  手机会显示谁在查看屏幕以及从何时开始
- Files from the PC go straight into Downloads
  电脑发来的文件直接存入手机的下载文件夹
- Shorter, clearer texts
  文字更简短、更清楚
- Unlock with phone waits until the PC has stayed unlocked for 30 seconds
  重启后，电脑需保持解锁 30 秒，之后才能用手机解锁
- Apps you open from the PC no longer pile up in the phone's recent apps
  从电脑打开的应用不再堆积在手机的最近任务中（Android 15 及以上，以及部分 Android 14 手机）
- Sharper app icons on the PC
  电脑上的应用图标更清晰
- nectarlink storage put no longer replaces a file on the phone
  nectarlink storage put 默认不再替换手机上的文件
- The phone's keyboard no longer flashes when you click a text field with the PC's mouse
  用电脑鼠标点击手机上的文本框时，手机键盘不再闪现
- Search in Settings finds what you mean
  设置中的搜索更懂你的意思
- The Command palette (Ctrl+K) finds settings and Chat
  命令面板 (Ctrl+K) 可以查找设置和聊天
- Setting up unlock with the phone on Windows says which password it needs
  设置手机解锁 Windows 时，会说明需要哪个密码
- Chats from apps are encrypted on the PC's disk
  来自应用的聊天在电脑上加密保存
- A PC's notification history is encrypted on the disk
  电脑上的通知历史记录现在加密保存
- A tidier pairing window on the PC
  电脑端配对窗口更清爽
- Home closes up columns no card uses
  电脑首页会自动收起没有卡片的空列
- App clones show their own name or a number
  应用分身会显示各自的名称或编号，更易区分
- The phone says when it's Android that asks
  需要 Android 系统授权共享屏幕时，手机会明确说明
- The Shelf opens with less work
  优化 Shelf 的加载方式，打开时更省资源
- The Shelf reopens faster on Windows
  在 Windows 上再次打开 Shelf 时更快
- Synced folders can be checked every 5 seconds
  同步文件夹可设为每 5 秒检查一次
- After Wake, the phone says when the PC may be waiting for sign-in
  唤醒电脑后，如果电脑可能在等待登录，手机会提示
- The call card says why there's no On PC button
  通话声音无法转到电脑时，通话卡片会说明原因
- Fewer questions on the phone
  手机上的询问更少
- Going back to 0.1.7 needs a copy of your data
  升级后的数据无法在 0.1.7 中打开；应用会保留一份升级前的副本 30 天，退回方法见使用指南
- Choose which devices see this PC's folders
  可选择哪些设备能查看这台电脑的文件夹
- Files from your phone open read only
  在电脑上打开手机中的文件时改为只读
- NectarLink asks which device gets what you share from another app
  从其他应用分享时，会询问要发送到哪台设备
- Questions from your devices come one at a time
  来自设备的请求改为逐个询问
- Your PC always shows when a phone is viewing its screen or webcam
  手机查看电脑屏幕或摄像头时，电脑上始终会有提示
- Pairing from a link compares a code on both devices
  通过链接配对时，需核对两台设备上的配对码
- While you're away from a PC, new texts, calls and photos stay on your phone too
  开启离开时隐藏通知后，新短信、来电和照片也只留在手机上
- Click a Deck tile to run it
  点击 Deck 磁贴即可运行，点击铅笔可编辑
- The mirror window has one short toolbar
  镜像窗口的工具栏更简洁，其余功能收进“更多”
- Bloom's surfaces are easier to tell apart
  Bloom 主题的界面层次更分明
- The Messages badge counts conversations
  消息角标改为按对话数量显示
- The sound boost for phone speakers is a setting
  手机扬声器声音增强改为可选设置，默认关闭
- NectarLink lets go of the memory of large pages
  离开占用较大的页面后，NectarLink 会释放内存
- New installs start with the Bloom theme
  手机端新安装时默认使用 Bloom 主题
- Automations can be for one phone
  自动化可只对某一部手机生效
- Lock on disconnect waits
  断开时锁定电脑前，会先确认手机已离开且无人操作
- NectarLink asks before sending to a LocalSend device without encryption
  向不加密的 LocalSend 设备发送前会先询问
- A device that removed yours now says so
  对方设备移除配对后，会明确提示你
- The lock screen tile speaks all the app's languages
  锁屏磁贴支持应用的所有语言
- The Shelf uses pointing-hand and grab cursors for clips and pin handles
  Shelf 中的内容和固定手柄改用更直观的鼠标指针
- Updated background battery steps for Infinix, Tecno and itel phones
  更新了 Infinix、Tecno 和 itel 手机的后台电池设置步骤
- The PC's screen on the phone has its controls as icons under the picture
  在手机上查看电脑屏幕时，控制按钮改为画面下方的图标
- Files shared from another app on the phone are no longer copied first
  从手机其他应用分享的文件不再先复制一份
- A crash inside another program's code says so
  若崩溃发生在其他程序的代码中，会直接说明
- Add folder starts with no phone folder picked
  “添加文件夹”不再预先选中手机文件夹
- Updates of the PC app arrive sooner
  电脑应用会更快收到并安装更新
- The Shelf's latest photo and screenshot are sent with their Send button
  Shelf 中的最新照片和截图改用发送按钮发送，不再支持上滑发送

### Fixed

- Switching pages on the PC no longer stutters
  电脑上切换页面不再卡顿
- Pairing gets through more often, and says what's wrong when it can't
  配对更容易成功，失败时会说明原因
- NectarLink says when Android blocks its network or a phone on a cable isn't ready
  Android 阻止联网或 USB 手机未就绪时会明确提示
- A USB cable is used as soon as it's plugged in
  插入 USB 线后立即通过 USB 传输
- NectarLink says USB only when the cable carries the connection
  只有真正通过数据线传输时才显示 USB
- A mirrored screen and app windows go on when you pull the cable
  拔下数据线后，屏幕镜像和应用窗口会继续
- A phone on a cable no longer disconnects every minute
  用数据线连接的手机不再每分钟断开一次
- NectarLink always comes back after an update on Windows
  在 Windows 上更新后，NectarLink 总会重新打开
- Update in the notification opens the PC app's window
  点通知中的“更新”会打开电脑应用窗口，显示进度和失败原因
- An update during a recording of the phone's screen waits until the recording is saved
  录制手机屏幕时更新，会先等录像保存完毕
- All contacts, calls and texts are listed
  联系人、通话和短信现在会全部列出
- Files over a USB cable go faster
  通过 USB 线传输文件更快，减少了丢包
- With its screen off, your phone finds its PC again sooner
  手机熄屏时，能更快重新连上短暂出现过的电脑
- The phone app is less likely to stop responding while a PC is connected
  连接电脑时，手机应用更不容易出现无响应
- The PC app no longer keeps a CPU core busy on some Windows PCs
  修复在部分 Windows 电脑上持续占满一个 CPU 核心的问题
- An update the PC app has found no longer disappears again for hours
  电脑应用找到的更新不再消失数小时
- The PC app no longer goes a day or more without looking for updates
  电脑应用不再出现一天以上不检查更新的情况
- Photos and videos copied to your PC keep the place they were taken
  复制到电脑的照片和视频会保留拍摄地点
- Automatic updates on Windows also install behind a proxy
  需要为账户设置代理才能上网，或电脑即将进入睡眠时，自动更新也能安装
- A notification no longer throws you out of a full-screen game
  玩全屏游戏时，新通知不再把你带回桌面
- Refresh connects again at once
  点“刷新”后立即重新连接
- NectarLink on the PC says so when it can't start
  电脑应用无法启动时会给出提示
- An automatic update of the PC app no longer closes it when you've just come back
  你刚回到电脑前时，自动更新不再关闭电脑应用
- An automatic update waits while files are copied from or to the phone's folder in File Explorer
  在文件资源管理器中与手机文件夹互相复制文件时，自动更新会等待
- The phone goes on looking for updates when Android never finished one
  安卓未完成某次更新时，手机仍会继续检查更新
- After an update, the phone reconnects by itself also when its first start takes long
  更新后首次启动较慢时，手机也会自动重新连接
- An update from the Linux tarball no longer breaks NectarLink when the disk is full
  磁盘已满时，通过 Linux 压缩包更新不再损坏应用
- On openSUSE, a package that did install no longer counts as failed
  在 openSUSE 上，已装好的软件包不再被误报为安装失败
- An AppImage in a folder with an apostrophe in its name opens again after an update
  文件夹名称含撇号时，AppImage 更新后能重新打开
- On Linux, NectarLink says when you have to install an update yourself
  在 Linux 上，需要手动安装更新时会给出提示
- Other apps freeze far less over the phone's folder in File Explorer
  手机没有响应时，其他应用因文件资源管理器中的手机文件夹而卡住的时间大幅缩短
- A program that deletes a whole folder in the phone's folder at once deletes all of it
  程序一次性删除手机文件夹中的整个文件夹时，会将其完整删除
- Uninstalling the PC app takes the phone's folder out of File Explorer
  卸载电脑应用后，手机文件夹会从文件资源管理器中移除
- Photos, videos and songs in a folder you delete in the phone's folder go to the phone's trash
  在手机文件夹中删除文件夹时，其中的照片、视频和歌曲会进入手机的回收站
- Moving or deleting a folder in the phone's folder no longer deletes files you never saw there
  移动或删除手机文件夹中的文件夹时，不再删除其中未显示过的文件
- With two phones, an app's menu in Apps closes when the page turns to the other phone
  连接两部手机时，“应用”页面切换到另一部手机后，已打开的应用菜单会自动关闭
- A reply you're writing to a notification stays
  正在撰写的通知回复，在该通知上移后仍会保留
- A click beside a dialog that's just closing no longer takes back your answer
  对话框关闭过程中，点击其外部不再撤销刚才的选择
- Searching in Calls starts at the first match
  在“通话”中搜索时，从第一条结果开始显示
- A conversation the phone couldn't read says so
  手机无法读取的对话会如实提示，不再显示“暂无消息”
- Windows: a folder you restore in the phone's folder brings its hidden files back to the phone
  Windows：在手机文件夹中还原的文件夹，会把其中的隐藏文件一并送回手机
- Folder sync leaves the phone's trash alone
  文件夹同步不再处理手机回收站中的文件
- In Steam's Game Mode, taps on the PC's screen land where you tap
  在 Steam 游戏模式下，点按电脑画面时会准确落在点按的位置
- In Steam's Game Mode, closing the PC's screen on the phone ends the capture cleanly
  在 Steam 游戏模式下，手机关闭电脑屏幕时会正常结束捕获
- The phone app no longer crashes when a menu closes during a back swipe
  返回手势过程中菜单关闭时，手机应用不再崩溃
- In Russian, the text about Elevated names the right Android versions
  俄语中关于 Elevated 的说明现已写明正确的 Android 版本
- The pairing page on the PC says what a phone shows during setup too
  电脑上的配对页面也会说明手机初始设置时的操作
- On a Mac, German, Spanish and French texts show the Mac's own keys
  在 Mac 上，德语、西班牙语和法语文字显示 Mac 自己的按键
- On Linux with X11, the packages recommend the libraries that find all monitors and the time since the last input
  Linux 安装包会推荐 X11 下识别所有显示器所需的库
- When two PCs ask for your phone's screen at once, both questions show
  两台电脑同时请求查看手机屏幕时，两个询问都会显示
- After Not now, a PC can't ask again for a few seconds
  选择“暂不”后，电脑几秒内不能再次询问，次数越多间隔越长
- Stop and Close all also end what is only starting
  “停止”和“全部关闭”也会结束正在启动的内容
- When you allow a second PC while another one has your phone's screen, the phone says so
  手机屏幕正共享给一台电脑时允许另一台，手机会说明情况
- A PC with 0.1.7 stops waiting when nobody answers on the phone
  手机上无人回应时，0.1.7 版的电脑不再一直等待
- Without Elevated, a PC that needn't ask gets no extra window before Android's own question
  没有 Elevated 时，无需询问的电脑不再在 Android 的询问之前多弹出一个窗口
- Type on phone says what to do when the phone asks first
  手机需要先询问时，“在手机上输入”会说明该怎么做
- A chat message and a camera request from the same PC stay apart
  同一台电脑的聊天消息和相机请求不再混淆
- After Stop sharing on the PC, your phone doesn't open its screen again by itself
  在电脑上停止共享后，手机不再自行重新打开电脑屏幕
- Two Quick actions widgets for two PCs each send to their own
  两台电脑各自的快捷操作小组件会发送到各自的电脑
- Pairing again after "Stop reconnecting" makes one connection
  “停止重新连接”后再次配对时，只建立一个连接
- A phone or PC whose app restarted is asked again for its texts, calls and wallpaper
  应用重启后，会重新获取短信、通话和壁纸
- "When phone connects" rules no longer run again when only the phone's app restarted
  仅手机应用重启时，“手机连接时”规则不再重复运行
- NectarLink opens on Linux when the graphics driver doesn't work
  Linux 显卡驱动无法工作时，NectarLink 也能打开
- Control PC works while the PC's mouse is on another device
  电脑的鼠标在另一台设备上时，手机的“控制电脑”仍可正常使用
- A PC's mouse no longer stays behind on another device
  电脑重启 NectarLink 或短暂断网后，它的鼠标不再留在另一台设备上
- A second PC's mouse no longer takes over from the first without a word
  第二台电脑的鼠标不再悄悄取代第一台的
- Unlock with phone no longer says that an account isn't set up
  无法判断电脑是否锁定时，手机解锁不再提示账户未设置
- Text in app windows is sharp again on a screen at 100% scaling
  在 100% 缩放的屏幕上，应用窗口中的文字恢复清晰
- Texts no longer show a second time under Google Messages
  短信不再在 Google Messages 下重复显示
- Settings says to restart the PC for as long as Windows may still use the camera from before an update
  更新后 Windows 可能仍在使用旧摄像头时，设置会提示重启电脑
- A pinned phone app opens when NectarLink wasn't running
  NectarLink 未运行时，也能打开固定的手机应用
- A PC's screen is sharp on your phone
  在手机上查看电脑屏幕时画面更清晰
- Scroll phone apps from your PC like with a finger
  在电脑上像用手指一样滚动手机应用
- A file changed on the phone isn't lost when you save it on Linux or a Mac
  在 Linux 或 Mac 上保存文件时，不再覆盖手机上的改动
- Synced files and downloads go on after a dropped connection
  连接中断后，同步的文件和下载会从中断处继续
- A file that changes while it's copied from the other device no longer arrives as a mix of both versions
  从另一台设备复制时发生变化的文件，不再混合两个版本
- A setting you search for in Settings always shows where it is
  在设置中搜索到的选项，总会显示其所在位置
- Turning the phone's screen on no longer drops a connection that only needs a moment to wake up
  点亮手机屏幕时，不再断开只需片刻唤醒的连接
- When a file can't be read while it's sent, the app says so in your language
  发送中的文件无法读取时，会以你的语言提示
- The mouse moves more smoothly on a Mac beside your PC
  鼠标在电脑旁边的 Mac 上移动更流畅
- A click on a Mac brings the window forward again on macOS 27
  在 macOS 27 上，点击窗口内容会再次将其置于前台
- A shortcut you send to a Mac lets go of its Command, Control, Option and Shift
  发送到 Mac 的快捷键会松开其 Command、Control、Option 和 Shift 键
- On a Mac, starting at login leaves NectarLink in the menu bar
  在 Mac 上，登录时启动的 NectarLink 会留在菜单栏中
- On a Mac, Cmd+M minimizes the window and Ctrl+Cmd+F fills the screen with it or takes it back
  在 Mac 上，Cmd+M 可最小化窗口，Ctrl+Cmd+F 可进入或退出全屏
- The PC says why a phone's or another PC's mouse stands still
  手机或另一台电脑的鼠标不动时，电脑会说明原因
- Elevated no longer restarts when Wireless debugging goes off while USB debugging is on
  USB 调试开启时，关闭无线调试不再导致 Elevated 重启
- On macOS 27, NectarLink leads you to the right permission
  在 macOS 27 上，会引导你前往正确的鼠标和键盘权限
- A VPN or proxy in TUN mode, such as Clash, no longer interrupts the PC's sound on the phone
  开启 Clash 等软件的 TUN 模式时，电脑声音在手机上播放不再中断
- Tecno, Infinix and itel phones stay connected with the screen off
  Tecno、Infinix 和 itel 手机熄屏后也能保持连接
- Typing from the PC works on vivo and iQOO phones
  在 vivo 和 iQOO 手机上，可以正常从电脑输入文字
- The PC no longer shows the wrong wallpaper for a phone
  电脑不再为手机显示错误的壁纸
- The PC says why Enter doesn't send
  按 Enter 无法发送时，电脑会说明原因
- Settings stay where they are when you pick Graphite
  切换到 Graphite 主题时，设置页的内容不再移位
- Appearance's icon in Settings looks like the others
  设置中的“外观”图标与其他图标一致
- The phone says all of what a PC may do with its files
  电脑请求访问手机文件时，会说明它还可以上传、重命名和删除文件
- Dropping a file with Shift held never moves it
  按住 Shift 拖入文件时始终为复制，不会移走原文件
- A file that's gone before the Shelf sends it says so
  文件在 Shelf 发送前已不存在时会给出提示，不再把路径当作文本发送
- A home screen shortcut to a PC you unpaired no longer sends to your other PC
  已取消配对的电脑，其主屏幕快捷方式不再把文件发到另一台电脑
- A reply that wasn't sent is no longer lost
  未发出的回复会保留并标明未发送；原来的 SIM 卡不在手机中时，会先提示再改用另一张
- A text on a SIM that's no longer in the phone says it wasn't sent
  手机中已取出或停用的 SIM 卡发短信时，会提示未发送（需更新手机应用）
- New messages in the open conversation count on the badge while the window is minimized
  窗口最小化时，已打开对话中的新消息也会计入角标
- The Connection Doctor no longer gives a phone's advice for another PC
  连接诊断检查另一台电脑时，不再给出手机的建议
- Going back to an older version with install.sh --version works on Debian, Ubuntu and openSUSE too
  在 Debian、Ubuntu 和 openSUSE 上，也可以用 install.sh --version 装回旧版本
- A deleted clip stays deleted
  删除的剪贴板内容不会再在重启后重新出现
- Clear everything on the PC clears more
  电脑端的“清除全部”现在清除得更彻底
- Unpairing a device removes everything the PC's settings kept about it
  取消配对后，电脑设置中不再保留该设备的信息
- A damaged database no longer keeps NectarLink from starting
  数据库损坏时也能正常启动，并尽可能保留已配对的设备
- One wrong value no longer resets every setting on the PC
  电脑端的设置文件中有一项出错时，不再重置全部设置
- Smoother mirroring uses less data over the relay too
  通过中继镜像时，“更流畅”画质现在也会减少数据用量
- On Windows 10, NectarLink Webcam no longer stays on its last picture when NectarLink crashes
  Windows 10：NectarLink 意外退出后，虚拟摄像头不再停在最后一帧
- A phone stops sharing its screen when the PC can't show its video
  电脑无法解码手机画面时，手机会停止共享屏幕
- A second phone no longer takes over the webcam or microphone
  第二部手机不再直接顶替正在使用的摄像头或麦克风，电脑会先询问你
- Type on phone goes on when the phone's sound stops on the PC
  手机声音停止在电脑上播放，或手机应用重启后，“在手机上输入”会继续工作
- Mirror brings the phone's window to the front when it's open already
  投屏窗口已打开时，再次点按“投屏”会将其置于最前，不再中断投屏和录制
- Phone sound on this PC plays again after a mirror window was muted
  投屏窗口曾静音后，“在此电脑上播放手机声音”现在能正常出声
- After a restart, the PC's sound goes back only to the phone it was on
  电脑重启后，声音只会回到原来那部手机上播放；“允许一次”在重启后也不再有效
- A no on the phone ends the wait on the PC
  在手机上拒绝投屏，或两分钟内无人应答后，电脑不再一直等待，并可重试
- Mirroring says what to do when the phone can't show its request
  手机关闭 NectarLink 通知、无法显示投屏请求时，电脑会说明该怎么做，不再显示内部错误
- Phone sound you turn off stays off, also while it's just starting
  手机声音刚开始传到电脑时将其关闭，现在会保持关闭
- A mirror recording ends and tells you when the drive is almost full
  磁盘快满时，镜像录像会立即停止、保存并提示你
- On Linux and Mac, a mirror recording is no longer lost when the drive has little room
  Linux 和 Mac：磁盘空间不足时，不再丢失镜像录像
- Chinese one-time codes work without a space after the label
  中文短信和通知中，数字紧跟“验证码”或“验证码为”时也能识别
- One PC that hangs no longer holds up your other PCs
  一台电脑卡住时，不再影响手机向其他电脑发送通知
- What you copied last stays on your other devices' clipboard
  其他设备的剪贴板始终保留你最后复制的内容
- A password or code from your phone is never sent on when another app puts it back on the clipboard
  其他应用把手机发来的密码或验证码放回剪贴板时，不会再被发送出去
- A copied password stays for its full minute when you copy it again
  再次复制同一密码时，会重新保留完整的一分钟
- What couldn't be sent says why in your language
  内容未能发送时，会用你的语言说明原因
- Clearing clipboard history also covers clips on their way
  清除剪贴板历史记录时，也包括正在传输的内容
- The code a phone shows to pair another device always works
  手机上用来配对其他设备的二维码现在始终有效
- A copied picture is sent to each device once
  复制的图片只会向每台设备发送一次，不再在设备间来回循环
- A picture copied on a Mac goes to your other devices
  在 Mac 上复制的图片现在也会发送到你的其他设备
- Show in folder and Open folder use the File Explorer window that already shows the folder
  “在文件夹中显示”和“打开文件夹”会使用已打开该文件夹的资源管理器窗口，不再重复打开新窗口
- A photo or file with an impossible date no longer interrupts photo backup, folder sync or a download
  日期异常的照片或文件不再中断照片备份、文件夹同步或下载
- The PC app no longer crashes now and then while it draws its icons
  修复电脑端绘制图标时偶尔崩溃的问题
- A PC short of memory no longer stops a transfer or the phone's screen
  电脑内存不足时，文件传输和手机画面不再因此中断
- Home's picture of your phone has the phone's own shape
  首页上的手机图片现在与手机的真实形状一致
- On Linux, NectarLink no longer crashes now and then as it starts
  在 Linux 上启动时不再偶尔崩溃
- The PC app no longer closes now and then as it opens
  电脑应用打开时不再偶尔自行关闭
- What another PC may do is yours to see and take back
  可查看并收回授予另一台电脑的权限
- Translated texts name switches and buttons as they're written
  各语言文案中的开关和按钮名称与界面一致
- Notification history kept for more than a day is still there after a restart
  保留超过一天的通知历史记录，重启后不再丢失
- The Redmi Note 12 Pro 4G shares its screen in H.264
  Redmi Note 12 Pro 4G 改用 H.264 共享屏幕
- A synced folder that goes PC to phone copies the PC folder you picked
  从电脑到手机的同步文件夹会复制你选择的那个电脑文件夹
- A text from the PC stays in the conversation it belongs to
  从电脑发出的短信会留在它所属的对话里
- Caps Lock is back as you left it on the PC beside this one
  相邻电脑上的大写锁定会恢复到你离开时的状态
- A shared file that can't be copied for lack of space isn't copied again every minute
  因空间不足无法复制的分享文件，不会再每分钟重复复制
- A link shared to a PC that's no longer paired isn't offered to another one
  分享到已取消配对的电脑的链接，不会再转给其他电脑
- Older messages load again after you switch conversations
  切换对话后，可以继续加载更早的消息
- A connected phone can sleep with its screen off
  手机熄屏闲置时，保持连接也能进入休眠
- A PC no longer stays out of reach after a network change on Windows
  Windows 上网络变化后，电脑不会再一直连不上
- Mirroring no longer crashes on a phone without Android's own screen sharing prompt
  手机缺少系统屏幕共享提示时，投屏不再崩溃
- Send files no longer closes the phone app on a phone without Android's own Files app
  手机缺少系统自带的“文件”应用时，发送文件不再导致应用关闭
- Assistive apps that press a switch change the setting too
  辅助应用按下开关时，设置现在也会保存
- Persian texts put names and numbers where they belong
  波斯语界面中的名称和数字现在显示在正确位置
- An AI agent that can't use a phone's storage says which switch to turn on
  AI 智能体无法使用手机存储时，会说明要打开哪个开关
- The phone's pairing page goes on accepting a PC after Cancel or Try again
  手机配对页取消或重试后，仍可接受电脑的配对
- Two Windows accounts on one PC both stay paired with your phone
  同一台电脑上的两个 Windows 账户可同时与手机配对
- Nearby devices keep showing up on busy networks
  网络繁忙时，附近的设备也能持续显示
- The phone app speaks Indonesian when you pick it
  手机应用选择印尼语后可正常显示
- Quitting works while the Shelf is open
  Shelf 打开时也能正常退出
- Beside this PC goes over quickly when you mean it, and not when you don't
  鼠标移到旁边的设备更快，也不再误移过去
- NectarLink reopens itself when Windows runs out of resources
  Windows 系统资源耗尽时，NectarLink 会自动重新打开
- Page Up and Page Down go to the next Reel
  Page Up 和 Page Down 可完整切换 Reels 视频
- Dragging a file from the Files app for Windows to the screen's edge works
  从 Windows 的 Files 应用拖文件到屏幕边缘现在有效
- Pair with the phone's camera before setup is done
  设置完成前也可用手机相机扫码配对
- No black strip on top of other apps while something is shared to NectarLink
  分享到 NectarLink 时，屏幕顶部不再出现黑条
- Music comes back after a call with more players on Windows
  通话结束后，Windows 上更多播放器会恢复播放
- The PC's Files view works without showing the phone in File Explorer
  电脑的文件视图无需在文件资源管理器中显示手机也能使用
- With Connect over mobile data off, NectarLink contacts no relay server at all
  关闭通过移动数据连接后，不再联系任何中继服务器
- Allowing NectarLink through Windows Firewall no longer opens it on public networks
  在 Windows 防火墙中允许 NectarLink 时，不再对公用网络开放
- Unpairing reaches the other device when it is slow to answer too
  对方设备响应较慢时，取消配对也能送达
- The Quick actions, Now playing and Unlock PC widgets load on Android 8 to 11
  快捷操作、正在播放和解锁电脑小组件可在 Android 8 至 11 上正常加载
- The phone app no longer says a connected PC is offline
  手机应用不再把已连接的电脑显示为离线
- The Connection Doctor no longer blames the router for a phone that went to sleep
  手机让 NectarLink 休眠时，连接诊断不再误判为路由器问题
- Unlock with phone can work on phones whose security chip can't read its own keys
  安全芯片无法读取自身密钥的手机也可以解锁电脑了
- The phone says that unlocking a Linux PC needs a one-time setup first
  手机会提示：解锁 Linux 电脑需要先做一次性设置
- Crash reports from Windows cover a kind of crash that left no trace before
  Windows 崩溃报告现在也包含以前不留痕迹的一类崩溃
- The Connection Doctor says when a phone is connected over the internet instead of your Wi-Fi
  手机通过互联网而不是 Wi-Fi 连接时，连接诊断会说明
- Mirroring and file transfers go on when the network changes for a moment
  网络短暂变化时，投屏和文件传输不再中断
- Report a problem on the PC says when you haven't written what happened
  在电脑上报告问题时，如果没有写明情况，发送前会提示
- A problem report has the PC's graphics card and driver version
  问题报告包含电脑的显卡和驱动版本
- The laser dot shows on the PC's screen again
  激光笔光点重新显示在电脑屏幕上
- Reconnect and Stop reconnecting on the PC's Home no longer trade places
  电脑首页的“重新连接”和“停止自动重连”按钮不再互换位置
- Pairing again connects the two devices, also after Disconnect or Stop reconnecting
  断开连接或停止自动重连后，重新配对会恢复连接
- Settings changed just before Windows shuts down or restarts are kept
  Windows 关机或重启前刚改的设置会保留
- The phone app says when your phone keeps closing it in the background
  手机经常在后台关闭 NectarLink 时，手机应用会提示
- Cancelling on one device while comparing codes says so on the other
  比对配对码时取消，另一台设备会显示已取消
- The pairing code always has your PC's Wi-Fi or Ethernet address
  配对二维码始终包含电脑的 Wi-Fi 或以太网地址
- Cancelling a pairing no longer says the other device couldn't be reached
  取消配对后，不再提示无法连接到另一台设备
- NectarLink on Windows no longer closes by itself while something plays on the PC
  修复电脑播放媒体时 Windows 版 NectarLink 自行关闭的问题
- Mirroring, sound and touches stay smooth while a file is being sent
  传输文件时，投屏、声音和触控保持流畅
- Sending the phone's clipboard no longer closes the app
  修复发送手机剪贴板时应用关闭的问题
- An app window goes back to full screen when a phone mod shrinks it
  应用窗口被手机改机模块缩小时，会自动恢复全屏
- Closing a mirror window on Windows no longer clicks what's under it
  修复在 Windows 上关闭镜像窗口时误点到下方内容的问题
- Start at login works for NectarLink installed with Nix
  通过 Nix 安装的 NectarLink 现在可以在登录时启动
- On Linux and macOS, NectarLink keeps running when the terminal it was started from closes
  在 Linux 和 macOS 上，关闭启动它的终端后 NectarLink 仍会运行
- The PC lets go of the mouse button when the phone's view of its screen ends in the middle of a drag
  手机查看电脑屏幕时在拖动途中断开，电脑会松开鼠标按键
- Accented letters typed in a phone's window stay in order
  修复在手机窗口中输入带声调的字母时顺序错乱的问题
- "Ask before sharing my screen" stays on for a PC you pair again
  重新配对电脑后，“共享屏幕前先询问”会保持开启
- "Share my clipboard with it" stays off for a PC you pair again
  重新配对电脑后，“共享我的剪贴板”会保持关闭
- Renaming a phone no longer starts a second photo backup folder
  重命名手机后，不再新建另一个照片备份文件夹
- Started without a display on Linux, the app says so
  在没有显示环境的 Linux 上启动时，会给出明确提示
- The press highlight on the phone's Home cards has room around the title
  手机首页卡片按下时的高亮不再紧贴标题
- Files in a phone's folder that Windows calls corrupt are made again if none of their data is on the PC
  手机文件夹中被 Windows 判为损坏的文件，若电脑上没有其数据，会重新生成
- With Flex mode off, app windows use the phone's own size and density
  关闭“灵活模式”后，应用窗口会使用手机自身的尺寸和密度
- USB only takes hold at once when it's on only on the phone
  只在手机上开启“仅 USB”时也会立即生效，连接不再切回 Wi-Fi
- With two PCs connected, the phone's Home shows the same one at every start
  连接两台电脑时，手机首页每次启动都显示同一台
- A phone near its PC moves off Bluetooth right away
  手机在电脑附近时，会立即从蓝牙切换到更快的连接
- A big file says it's being prepared before it goes
  大文件发送前会显示正在准备
- A file shows once on the phone's Home
  同一文件在手机首页只显示一次
- A paused transfer shows the same percentage and size on both devices
  暂停的传输在两端显示相同的进度和大小
- The mirror window says when the connection was lost
  连接断开时，投屏窗口会说明原因
- Phone setup says why no PC turns up
  手机设置向导会说明为何找不到电脑
- Elevated clears up helpers that 0.1.7 left running
  Elevated 会清理 0.1.7 遗留的后台进程
- Folder sync never overwrites or deletes a file it couldn't check
  文件夹同步不会再覆盖或删除未能核对的文件
- Folder sync deletes nothing after it was cut short
  文件夹同步中途中断后，不会再误删另一端的文件
- A file you change while it waits to be sent goes as it is now
  等待发送期间修改过的文件，会按最新内容发送
- LocalSend requests no longer pile up
  LocalSend 传输请求的通知不会再越积越多
- Folder sync no longer fills your PC's drive
  文件夹同步不会再占满电脑硬盘，放不下的文件会先跳过
- A synced folder no longer shows a notification for every small change
  同步文件夹时，不再为每次小改动弹出通知
- Synced folders that would mix are refused or paused
  会导致文件混在一起的同步文件夹将被拒绝或暂停
- A reinstalled phone keeps its synced folders and photo backup
  手机重装应用后，同步文件夹和照片备份仍会保留
- Files stay on the PC when there's no Recycle Bin for them
  没有回收站可用时，文件会保留在电脑上
- Taking out an SD card during a sync no longer leaves an "SD card" folder
  同步时取出 SD 卡，不会再在手机存储中留下“SD card”文件夹
- Android 8 and 9 say where received files really are
  Android 8 和 9 会如实显示接收文件的保存位置
- Clearing the received-file history keeps files that still wait to be saved
  清除接收记录时，会保留尚未保存的文件
- Dragging a photo out gives the full photo
  拖出照片时会得到原图，窗口也不再卡住
- Sound and the call microphone carry on
  插拔耳机或音箱时，声音和通话麦克风不再中断
- Find my PC is heard on a muted PC
  电脑静音时，“让电脑响铃”的声音也能听到
- Recording a mirrored phone goes on in a second file when you turn it
  录制手机屏幕时旋转手机，会接着录到第二个文件
- "Ask before sharing my screen" covers the PC's keyboard and mouse too
  “共享屏幕前先询问”现在也适用于电脑的键盘和鼠标
- The volume buttons change the phone's loudness while it's the PC's speaker
  手机用作电脑扬声器时，音量键可调节手机音量
- Copying the same text again sends it again
  再次复制相同的文本时，会重新发送
- A game controller drives the phone only while its window is in front
  仅当手机窗口在最前面时，手柄才会操控手机
- With a phone beside the PC, keys follow the keyboard layout in use
  用电脑键盘操作旁边的手机时，按键会遵循当前键盘布局
- A Mac's display wakes up when your PC's mouse comes over
  电脑的鼠标移到 Mac 上时，会唤醒 Mac 的屏幕
- With two PCs, one that disconnects no longer takes the other's mouse off your phone
  连接两台电脑时，其中一台断开不再让另一台的鼠标从手机上消失
- The keyboard works on another PC beside this one after NectarLink restarts
  重启 NectarLink 后，键盘也能操作旁边的另一台电脑
- Accents reach the device beside your PC
  在旁边的设备上输入时，重音符号不再丢失
- The device you pick on the PC stays selected
  在电脑上选中的设备不会再自动切换
- The camera window says when the picture stopped and why
  相机画面停止时，窗口会说明时间和原因
- Keys held while your PC hangs no longer all run when it's back
  电脑卡顿时按下的键，恢复后不再一次性全部触发
- A recording on the phone survives the app being closed
  关闭手机应用后，录音不会丢失
- Closing a PC video right after seeking no longer freezes the phone app
  修复拖动进度后立即关闭电脑视频时手机应用卡死的问题
- The volume buttons turn slides only in Slides
  音量键仅在“幻灯片”（原“演示”）页面用于翻页
- Unplugging headphones mutes the PC's sound on your phone
  拔下耳机后，手机上播放的电脑声音会自动静音
- A photo or scan your PC didn't get is kept on the phone
  电脑未收到的照片或扫描件会保留在手机上
- Your PC stops waiting when you decline its webcam request
  在手机上拒绝摄像头请求后，电脑不再一直等待
- The phone's rotation and speaker volume come back after mirroring
  镜像结束后，手机的旋转设置和扬声器音量会恢复原样
- Another paired PC is no longer taken for your phone
  不再将另一台已配对的电脑误认为你的手机
- Files saved in a phone's folder in File Explorer always reach the phone
  在文件资源管理器中存入手机文件夹的文件，一定会传到手机
- A file you put in a phone's folder in File Explorer never replaces one it didn't show
  存入手机文件夹的文件，不会再覆盖手机上未显示的同名文件
- A file sent from Files never replaces one on the phone
  从文件视图发送的文件，不会再覆盖手机上的同名文件
- Deleting in Files needs a second press of its own
  在文件视图中删除时，需要再按一次确认
- The phone's folder keeps answering during big copies on Linux
  在 Linux 上复制大文件时，手机文件夹不再失去响应
- A script that writes to a phone's folder on Linux no longer sends the whole file for every command in it
  在 Linux 上，脚本写入手机文件夹时，不再每条命令都重传整个文件
- The Linux installer opens the firewall for the port NectarLink really uses
  Linux 安装程序现在会为 NectarLink 实际使用的端口开放防火墙
- Connection Doctor reads the firewall of the network you're on, on Linux
  在 Linux 上，连接诊断会读取当前网络所用的防火墙规则
- The phone's gamepad and pen work on Linux without the installer script too
  在 Linux 上，直接安装 .deb 或 .rpm 也能使用手机的手柄和触控笔
- A tap on a Linux PC's screen never clicks somewhere else
  在手机上点按 Linux 电脑的画面时，不再误点其他位置
- Another PC's mouse no longer goes over to Sway, Hyprland and other Wayland desktops that don't let it move the pointer
  Sway、Hyprland 等无法移动指针的桌面不再接收其他电脑的鼠标
- Phone notifications show on Sway, i3 and Hyprland from the first one on
  在 Sway、i3 和 Hyprland 上，手机通知从第一条起就能显示
- Connection Doctor says when a Mac isn't on a network
  Mac 未连接网络时，连接诊断会明确提示
- Connection Doctor on Linux no longer says something works because a program for it is installed
  在 Linux 上，连接诊断会检查功能是否真正可用，而不只是是否已安装
- Copying to a full phone on Linux no longer fills your PC
  在 Linux 上，向已满的手机复制文件不再占满电脑空间
- A phone that stops halfway through a file no longer hangs its folder
  在 Linux 和 Mac 上，手机读取文件中途卡住时，文件夹不再失去响应
- On Linux, a file that didn't reach the phone is kept when NectarLink ends
  在 Linux 上，NectarLink 退出时会保留未传到手机的文件
- Two programs can write to one phone file on Linux
  在 Linux 上，两个程序同时写入手机上的同一文件时不再互相覆盖
- Elevated starts more reliably
  Elevated 启动更可靠，不再卡在启动中
- Touches and keys from your PC keep working
  手机安装或移除应用时，电脑的触控和按键操作不再中断
- Saying no to a permission stays a no
  拒绝权限后，不再自动跳转到系统设置
- Saving over a file in a folder you picked on the phone keeps the old file
  覆盖手机所选文件夹中的文件时，新文件完整写入前会保留旧文件
- The phone says when a received file can't be saved to Downloads
  收到的文件无法存入“下载”时会提示，并可重试
- Phone updates wait for Wi-Fi and a quiet moment
  手机更新会等到连接 Wi-Fi 且空闲时再进行
- With the screen off, your phone looks less often for a PC that's off
  手机息屏时会减少查找已关闭的电脑，更省电
- Files you get from your PC show their progress and can be cancelled
  接收电脑发来的文件时会显示进度，并可取消
- Text shared to a PC is the text the phone showed you
  分享到电脑的文字与手机上显示的一致
- Files another app shares through NectarLink are saved on the PC
  其他应用通过 NectarLink 分享的文件会直接保存到电脑
- Widget buttons are easier to tap
  小组件按钮更容易点按
- Shortcuts from your phone press the right key on a Mac
  从手机向 Mac 发送快捷键时，不同键盘布局下也能按对键
- A Mac checks that it really locked
  从手机锁定 Mac 后，会确认是否真正锁定
- The Mac app follows the system while it runs
  Mac 应用会随时跟随系统的深色模式、网络等变化
- NectarLink says when macOS keeps it from reading what you copy
  macOS 不允许读取复制的内容时，NectarLink 会给出提示
- Copied pictures and screenshots are much smaller on Linux and Mac
  在 Linux 和 Mac 上，复制的图片和截图体积大幅减小
- Pictures with #, % or ? in their name show again
  文件名中含有 #、% 或 ? 的图片可以正常显示了
- Problem reports kept for later are really sent
  修复稍后发送的问题报告始终发不出去的问题
- Report a problem keeps what you're writing
  填写问题报告时，切换界面不会再丢失内容
- Your reports shows the answers and your own replies
  “你的报告”会显示收到的答复和你的回复
- Share by QR code says when nothing is shared
  通过二维码分享时，未分享任何内容会给出提示
- Clearing the Timeline no longer deletes chat messages
  清除 Timeline 时，不再删除聊天消息
- Files can be attached in a chat with a connected PC
  与已连接的电脑聊天时可以添加文件
- NectarLink connects right away on Linux PCs without Bluetooth
  在没有蓝牙的 Linux 电脑上，NectarLink 可立即连接
- On Wayland, Settings shows your desktop's own shortcut keys
  在 Wayland 上，设置中会显示桌面环境实际使用的快捷键
- Replies go to the right chat
  修复聊天重名时回复发错对象的问题
- Big transfers resume without starting over
  大文件传输中断后可继续，无需从头开始
- Copying a large picture no longer freezes the window
  复制大图片时，窗口不再卡住
- QR code links stay open while files are still coming
  文件仍在传输时，二维码链接会保持有效
- One broken file no longer stops a LocalSend transfer
  单个文件出错时，不再中断整个 LocalSend 传输
- Text backups ask again for pictures they missed
  短信备份会重新获取之前遗漏的图片
- Find phone in the tray no longer rings another PC
  从托盘查找手机时，不再误让另一台电脑响铃
- If the system can't open this PC's key
  系统无法打开这台电脑的密钥时，会给出提示并可更换新密钥
- An update that can't be installed no longer reopens the app again and again
  更新无法安装时，应用不再反复重启
- Instant Hotspot works on Windows 11 with location turned off
  在 Windows 11 上，关闭定位后也能使用“即时热点”
- Start with Windows shows as off
  在任务管理器中禁用自启动后，“随 Windows 启动”会如实显示为关闭
- A phone app's desktop shortcut no longer replaces the PC's own
  手机应用的桌面快捷方式不再覆盖电脑上的同名快捷方式
- Unmuting a phone brings back its own volume
  取消手机静音后，会恢复原来的音量
- Update no longer installs a release that was taken back
  点“更新”时，不再安装已撤回的版本
- Setup says so when a file was in use
  更新时若文件被占用，安装程序会给出提示
- An update on Windows that can't finish leaves the version you had
  Windows 上的更新若无法完成，会保留原有版本
- An update no longer cuts off NectarLink in another account on the same PC
  更新不再中断同一台电脑上其他账户正在使用的 NectarLink
- Files show as pictures only when they are
  只有真正的图片文件才会显示为图片
- Apps opens at the top again
  打开“应用”页面时会从顶部开始显示
- Phone notifications reach your PC again on phones that don't connect NectarLink's notification access
  修复部分手机的通知无法传到电脑的问题
- Control PC's touchpad no longer stops moving the pointer until the phone app restarts
  修复“控制电脑”的触控板失灵、需重启应用才能恢复的问题
- Line breaks in text you paste into Control PC's typing field reach the PC
  粘贴到“控制电脑”输入框的多行文字会在电脑上正确换行
- The phone can move the PC's pointer again when every window is closed
  关闭所有窗口后，手机可以重新移动电脑的光标
- The PC app no longer crashes on Windows when a file picker opens a second time
  修复在 Windows 上再次打开文件选择窗口时崩溃的问题
- The phone app no longer runs out of memory after you copy pictures
  修复在手机上复制图片后应用内存不足的问题
- The media tray icon has a menu of its own on Linux
  在 Linux 上，媒体托盘图标有了独立的菜单
- Start at login works on Hyprland, sway and other Linux window managers
  “登录时启动”现已支持 Hyprland、sway 等 Linux 窗口管理器
- NectarLink uses less memory on Linux
  降低了在 Linux 上的内存占用
- The phone's screen, its camera and another PC's screen fill their tile on Hyprland, Sway and niri
  在 Hyprland、Sway 和 niri 上，手机屏幕、相机和其他电脑的画面窗口会填满平铺区域
- Nectar Island no longer takes half the screen on Hyprland
  在 Hyprland 上，Nectar Island 不再占据半个屏幕
- Messages shows which SIM a text goes out on by name
  “消息”会显示发送短信所用 SIM 卡的运营商名称
- One device leaving no longer cuts off another device's control of the PC
  一台设备断开时，不再影响另一台设备对电脑的控制
- A link you send to a paired device opens once
  修复发送到已配对设备的链接被重复打开的问题
- The Linux installer adds the libraries NectarLink needs to open its window
  Linux 安装程序会自动补齐 NectarLink 打开窗口所需的库
- The AppImage opens on X11 desktops without libxcb-cursor
  在没有 libxcb-cursor 的 X11 桌面上也能打开 AppImage
- Phone apps in their own windows are sharp and as large as PC apps
  独立窗口中的手机应用显示清晰，大小与电脑应用一致
- The phone's Desk clock reads correctly in Arabic, Hebrew, Persian and Urdu
  修复桌面时钟在阿拉伯语、希伯来语等语言下显示反向的问题
- Mirroring your phone's screen no longer raises the phone's own volume to 100%
  镜像手机屏幕时，不再将手机音量调到 100%
- LocalSend nearby explains missing paired devices and drops devices that are gone
  “附近的 LocalSend”会说明为何不列出已配对设备，并移除已离开的设备
- Typing with an input method and pasting into app windows work while the phone is locked
  手机锁定时，也能在应用窗口中用输入法打字和粘贴
- A cancelled transfer stays cancelled
  已取消的传输不会再重新开始
- Answers to a problem report you sent keep reaching the app
  你提交的问题报告有新答复时，应用会持续收到
- Nectar Island stays centred after a screen size change
  屏幕分辨率改变后，Nectar Island 仍会保持居中
- The phone's pointer no longer freezes and flies around when crossing over on phones that can't report where it is
  修复鼠标移到部分手机上时指针卡住或乱跳的问题
- Paused players stay switchable on Nectar Island
  在 Nectar Island 上可切换回已暂停的播放器
- Agents can copy big phone files to the PC
  智能体可以将手机上的大文件复制到电脑
- The phone app no longer stops responding when mobile signal changes on some phones
  修复部分手机在移动信号变化时应用无响应的问题
- Problem reports have more room for what matters
  问题报告能容纳更多有用的内容
- Problem reports arrive from networks that block Cloudflare's workers.dev
  在屏蔽 Cloudflare workers.dev 的网络中也能提交问题报告
- Clean text in the Fluent sidebar over Mica and Acrylic
  Fluent 主题启用 Mica 或亚克力效果时，侧边栏文字更清晰
- The phone entry in the sidebar stays visible in short windows
  窗口较矮时，侧边栏中的手机仍会显示
- Send more than 10 GB from the phone at once
  可从手机一次发送超过 10 GB 的文件
- Incoming files usually go straight to the drive you save them on
  收到的文件通常会直接写入你选择的保存磁盘
- Using the phone as a webcam on a Mac isn't in this preview yet
  此 Mac 预览版尚不支持将手机用作摄像头
- Nectar Island stays in its place during calls
  通话时 Nectar Island 会保持在原来的位置
- App windows say when the phone refuses their taps
  手机拒绝应用窗口的点按时，会提示该如何设置
- Typing from the PC into a text box that won't take Assist's text pastes it instead
  文本框不接受 Assist 输入时，会改用粘贴方式输入
- The Wireless debugging pairing notification stays on its own
  无线调试配对通知不再与其他通知合并
- Call sound on PC holds on more phones
  更多手机可以稳定地在电脑上播放通话声音
- Another try for the PC's mic in calls on MediaTek phones
  改进联发科手机通话时使用电脑麦克风的兼容性
- The phone app no longer closes when a Bluetooth link drops as it opens
  修复蓝牙连接刚建立就断开时手机应用闪退的问题
- The screen comes back at its brightness on ColorOS after Turn phone screen off
  修复 ColorOS 手机重新亮屏后亮度过低的问题
- Folder sync updates files on the phone again
  修复部分手机上文件夹同步无法更新文件的问题
- The phone app no longer closes over an unusual notification
  修复手机应用读取异常通知时闪退的问题
- Clicks on the PC's taskbar from the phone
  修复从手机点击电脑任务栏图标没有反应的问题
- Home shows how a device is connected right away
  连接方式改变后，首页会立即更新显示
- Phone notifications keep their icons, and stay on the phone once you walk away
  手机通知会保留应用图标，离开电脑后通知只留在手机上
- Phone screen mirroring no longer stays frozen after using the phone's own screen recorder
  修复使用手机自带录屏后镜像画面卡住的问题
- Screen mirroring no longer asks to continue when asking is off and Elevated is running
  关闭询问且 Elevated 运行时，开始屏幕镜像不再弹出确认
- Home remembers which device you picked
  手机首页会记住你选择的设备
- The phone says when the PC is on its hotspot
  电脑连接手机热点时，手机上会明确显示
- Fewer sudden closes on Windows while sharing the PC's screen with NVIDIA graphics
  减少使用 NVIDIA 显卡共享电脑屏幕时的意外退出
- Type on phone no longer keeps the placeholder
  修复在手机上输入时占位文字混入内容的问题
- Open and Show in folder work for photos saved to your gallery folder
  修复移到图库文件夹的照片无法打开或定位的问题
- Clipboard permissions also apply when an AI agent pins or deletes a clip
  AI 智能体固定或删除剪贴内容时，同样受剪贴板权限限制
- Folder sync skips links to other folders
  文件夹同步会跳过指向其他文件夹的链接
- Stopping a mirror with Elevated stays stopped
  使用 Elevated 时，停止镜像后不再重新请求或误停新镜像
- Elevated connects again after pairing on Android 17
  修复 Android 17 上配对后 Elevated 无法连接的问题
- Esc closes only what's on top
  按 Esc 只会关闭最上层的界面
- The phone's webcam state stays right after you stop or switch it
  停止或切换手机摄像头后，状态显示不再出错
- Live notifications keep their pace
  进度和媒体等实时通知的更新节奏更稳定
- Files saved from your phone get separate names even when only the capitalization differs
  保存手机文件时，仅大小写不同的文件也会分别命名
- Crash reports say more
  崩溃报告包含更多有助于排查的信息
- On Linux laptops, the NVIDIA graphics card can stay asleep while you use the webcam, mirroring or screen sharing
  在 Linux 笔记本上使用摄像头、镜像或屏幕共享时，不再唤醒休眠的 NVIDIA 显卡
- Copying a file from the phone's storage notices when the file changed
  从手机存储复制文件时，能发现文件中途被修改
- Phone notifications for transfers, links and PC media show even before NectarLink's service starts
  NectarLink 服务未启动时，也能显示传输、链接和电脑媒体通知
- Files queued over Bluetooth wait for Wi-Fi or a cable instead of failing
  仅有蓝牙连接时，文件会等待 Wi-Fi 或数据线，不再直接失败
- Phone folders whose name has a | in it stay listed
  名称中含有 | 的手机文件夹不会再从列表中消失
- The queue count leaves out a file that's already sending
  等待发送的数量不再计入正在发送的文件
- Agents can search text and chat conversations
  智能体可以搜索短信和聊天对话
- PC media plays again after a call more reliably
  通话结束后，电脑媒体能更可靠地恢复播放
- Reduce motion also turns off the system's window animation
  减弱动态效果也会关闭系统的窗口动画
- A phone's download you dismiss on the PC stays away while it runs
  在电脑上关闭的手机下载通知，下载期间不再反复弹出
- A PC you pair again while it's connected no longer shows as offline
  重新配对已连接的电脑后不再显示为离线
- A pairing that fails says why
  配对失败时会显示正确的原因
- On Linux, media keys and Bluetooth no longer stop working until you restart NectarLink
  在 Linux 上，媒体键和蓝牙不再失效到重启 NectarLink 为止
- Stop in Android's list of active apps keeps NectarLink off
  在 Android 的活动应用列表中停止 NectarLink 后，它会保持关闭
- Open this PC's folders in setup lets the phone see them
  在设置向导中开启“打开这台电脑的文件夹”后，手机现在能看到它们
- Pair a new phone in the Command palette shows the code
  命令面板中的“配对新手机”现在会直接显示配对码
- A Mac no longer offers what it can't do yet
  Mac 上不再显示暂不支持的选项
- Uninstalling a phone app through an AI agent, the API or the command line leaves its clone and work copy alone
  通过 AI 智能体、API 或命令行卸载应用时，不再连带删除其分身和工作副本
- An automatic update your phone refuses tells you, and isn't tried again every hour
  手机拒绝自动更新时会通知你，不再每小时重试
- Mirroring, the webcam and the microphone keep the phone awake for as long as you use them
  使用镜像、摄像头或麦克风期间，手机会一直保持唤醒
- NectarLink in a work profile or for a second user leaves the main user's clipboard and app alone
  在工作资料或其他用户中运行时，不再读写主用户的剪贴板
- The NectarLink and USB only tiles ask to unlock the phone first
  在锁屏上使用 NectarLink 和仅 USB 快捷开关前需先解锁
- The NectarLink tile says Off when NectarLink isn't running
  NectarLink 未运行时，快捷开关现在会显示为关闭
- A notification from your PC that's gone right away no longer stays on the phone
  电脑上很快消失的通知不再滞留在手机上
- NectarLink restored on a new phone runs its first setup again
  在新手机上恢复 NectarLink 后，会重新运行首次设置
- A drive that fills up while files are saved says so on both devices
  保存文件时磁盘已满，两台设备都会说明原因
- The PC app stays quick after you send or receive thousands of files at once
  一次收发数千个文件后，电脑应用依然流畅
- A text goes only to who you picked for it
  短信只会发给你为它选择的收件人
- A phone call that ends no longer ends your WhatsApp call on the PC
  普通来电结束后，电脑上的 WhatsApp 通话不再被一起结束
- A "When phone rings" rule runs once per call
  “手机响铃时”规则每次来电只运行一次
- The PC shows what came while the phone was away
  手机重新连接后，打开的对话和通话记录会立即更新
- Missed calls keep their badge while the window is minimized
  窗口最小化时，未接来电的角标不再消失
- New picture messages and group texts count as unread on the PC
  新的彩信和群组短信现在也会在电脑上计为未读
- A text your phone did send no longer stays "Not sent" on the PC
  手机已发出的短信在电脑上不再一直显示“未发送”
- Notifications from your PC go away on the phone once you clear them on the PC
  在电脑上清除的通知，手机重启应用后也会同步清除
- A reply says when it may have gone out
  回复可能已经发出时，会明确告诉你
- What you answer an agent counts, also after it stopped waiting
  AI 智能体停止等待后，你的回答仍然有效
- A problem report made on the PC keeps the log your phone shared
  在电脑上修改问题报告时，会保留手机已共享的日志
- Clicking a chat's notification opens that chat
  点击聊天通知会打开对应的聊天
- A message with a wrong date no longer freezes its chat
  日期错误的消息不再让聊天停留在旧内容
- An old code no longer comes back to the clipboard
  旧验证码不再被重新复制到剪贴板
- Unpairing a phone no longer brings back badges from another one
  取消配对一部手机后，其他手机的已读状态不再丢失
- A rule runs at most once in 5 seconds for a phone
  同一规则对同一部手机 5 秒内最多运行一次
- An AI agent asks for each Deck tile, and before it replaces a file on your phone
  AI 智能体会按每个 Deck 磁贴分别询问，替换手机文件前也会询问
- Settings now shows when the local API couldn't start because another program was using its port
  端口被其他程序占用导致本地 API 无法启动时，设置中会显示
- An AI agent's request to delete or copy photos shows them
  AI 智能体请求删除或复制照片时，会显示具体是哪些照片
- The PC no longer says a phone has no contacts or calls when it only couldn't read them
  读取联系人或通话记录失败时，电脑不再误报“没有”，并保留原有联系人
- Setup on the PC shows the code when a phone starts pairing
  手机开始配对时，电脑的设置向导会显示要核对的代码；此时跳过设置也会显示
- Setup on the phone shows the code also after its pairing step
  手机设置向导过了配对步骤后再开始配对，也会显示要核对的代码；点“完成”不再取消配对
- Setup on the phone stops searching for PCs when the screen goes off
  手机设置向导停在配对步骤时，熄屏后不再继续搜索电脑，更省电
- On a Mac, setup, the features guide and the phone's files name the Mac's keys
  在 Mac 上，设置向导、功能指南和手机文件页会显示 Mac 的按键（⌘K，而不是 Ctrl+K）
- The phone's gamepad presses the right X and Y in games on Linux
  修复手机手柄在 Linux 游戏中 X 与 Y 颠倒的问题
- The phone's gamepad does what your thumbs mean
  手机手柄更准确地识别拇指操作，减少误触
- The phone's gamepad says why it doesn't play
  手机手柄无法使用时会说明原因
- A controller attached to the phone lets go of its sticks
  切到其他窗口时，手机所接手柄的摇杆会自动松开
- Several phones as gamepads don't disturb each other
  多部手机同时用作手柄时不再互相干扰
- Play, pause and skip on the PC also reach music apps on your phone that ignore other apps' controls
  电脑上的播放、暂停和切歌也能控制不理会其他应用的手机音乐应用
- On a PC with two graphics cards, your phone's screen is decoded on the one that draws it
  电脑有两块显卡时，手机画面在绘制界面的那块显卡上解码
- The PC's window opens in one go
  电脑上的窗口绘制完成后再一次性显示
- A call started from Messages or Ctrl+K goes out on the SIM you picked under Call with
  从“消息”或 Ctrl+K 拨打电话时，会使用“拨号使用”中选定的 SIM 卡
- Ctrl+K no longer changes what the Calls page shows
  按 Ctrl+K 不再改变“通话”页面显示的内容
- Clearing your call history or deleting all the texts in a conversation on the phone now clears them on the PC too
  在手机上清空通话记录或某个对话的短信后，电脑上也会清除
- Pairing goes on while you check the Wi-Fi
  配对连接过程中切换到 Wi-Fi 设置，配对也会继续
- With two or more devices, a page stays on the one you opened
  有多台设备时，页面会停留在你打开的那一台
- Long messages at the bottom of the PC's window show in full
  电脑窗口底部的长消息会完整显示
- Sending texts works while the phone is slow to list its conversations
  手机较慢列出对话时，也能发送短信
- An automatic update waits for Save and Send on the Files page
  自动更新会等待“文件”页面上的保存和发送完成
- Photo backup counts a photo only once it's on the disk
  照片写入磁盘后才算已备份
- Uninstalling on Windows says when a backup of texts and calls goes too
  在 Windows 上卸载时，会提示短信和通话的备份也会被删除
- On the Files page, what you pick or name no longer goes to another phone
  在“文件”页面选好的文件不再发送到另一部手机
- In right-to-left languages, the arrow keys follow the photos
  在从右到左的语言中，方向键与照片顺序一致
- Setup shows its steps when your Windows user name has an apostrophe
  Windows 用户名带撇号时，安装程序也会显示步骤
- Turning the phone no longer cancels the photo a PC asked for
  旋转手机不再取消电脑请求的照片
- Editing an older chat note on the phone keeps the new one you were writing
  在手机上编辑旧消息时，正在写的新消息会保留
- Sharing text with half an emoji no longer closes NectarLink on the phone
  分享含有半个表情符号的文字时，手机应用不再闪退
- Find phone rings on Android 17 also after a restart or an update
  在 Android 17 上，重启或更新后“查找手机”也会响铃
