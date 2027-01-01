// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import QtQuick
import app.nectarlink

// Calls: recent calls and contacts on the left, the active call and a
// keypad dialer on the right. Audio stays on the phone; calls and texts
// started here go through the phone.
Item {
    id: page
    property bool active: false
    // The switch to this page is over (PageHost).
    property bool settled: active
    // The phone shown (the one on Home).
    property string deviceId
    property string deviceName
    // "recent" (call log) or "contacts".
    property string tab: "recent"
    // Contact shown above the keypad when picked from the list.
    property var selectedContact: null

    signal textRequested(string number, string name)

    readonly property var callLog: { try { return JSON.parse(PhoneCall.callLog) } catch (e) { return [] } }
    readonly property var contacts: { try { return JSON.parse(PhoneCall.contacts) } catch (e) { return [] } }
    // Chinese names also match their pinyin (search.rs).
    readonly property string query: search.text.trim()

    readonly property var shownCalls: query.length === 0 ? callLog
        : callLog.filter(c => AppController.textMatches(query, (c.name || "") + " " + c.number, c.name || ""))
    SyncModel { id: recentModel }
    onShownCallsChanged: {
        const another = recentList.shownQuery !== query
        recentList.livens = livensFor(recentModel, shownCalls, recentList)
        recentModel.sync(shownCalls)
        // Another search starts with its first row.
        if (another)
            recentList.positionViewAtBeginning()
        searchFurther()
    }
    // Whether a change of a list moves its rows: a call that comes in does,
    // another search doesn't, nor older ones at the end or the first ones.
    function livensFor(model, rows, list) {
        const same = list.shownQuery === query
        list.shownQuery = query
        return same && settled && model.count > 0
            && !(rows.length > model.count && String(rows[model.count - 1].id) === model.idAt(model.count - 1))
    }
    // The log comes 50 calls at a time: a search with little to show goes on
    // through the older ones.
    readonly property bool searching: shownTab === "recent" && query.length > 0 && PhoneCall.moreLog && shownCalls.length < 12
    onSearchingChanged: searchFurther()
    // How many there were at the last try: one that brought none isn't repeated.
    property int searchedFrom: -1
    onQueryChanged: searchedFrom = -1
    function searchFurther() {
        if (!active || !searching || PhoneCall.loadingOlder || callLog.length === 0 || callLog.length === searchedFrom)
            return
        searchedFrom = callLog.length
        Qt.callLater(PhoneCall.loadOlder)
    }
    Connections {
        target: PhoneCall
        function onLoadingOlderChanged() { page.searchFurther() }
    }

    readonly property var shownContacts: query.length === 0 ? contacts
        : contacts.filter(c => {
            const nums = (c.numbers || []).map(n => n.number + " " + (n.label || "")).join(" ")
            return AppController.textMatches(query, c.name + " " + nums, c.name)
        })
    SyncModel { id: contactModel }
    function syncContacts() {
        const rows = shownContacts.map(c => ({ id: String(c.id), contact: c }))
        const another = contactList.shownQuery !== query
        contactList.livens = livensFor(contactModel, rows, contactList)
        // Another search is filled anew: with thousands of contacts, finding what
        // differs takes far longer at each letter.
        if (another)
            contactModel.clear()
        contactModel.sync(rows)
        if (another)
            contactList.positionViewAtBeginning()
    }
    onShownContactsChanged: syncContacts()

    // Recent and Contacts are side by side, as in the choice above them.
    onTabChanged: {
        const way = (tab === "contacts" ? 1 : -1) * (Qt.application.layoutDirection === Qt.RightToLeft ? -1 : 1)
        const turn = tab === "contacts" ? contactsTurn : recentTurn
        turn.come(way * Theme.pageTravel, 0)
    }

    // Digits for matching a typed number to a contact.
    function digits(s) {
        const d = (s || "").replace(/\D/g, "")
        return d.length > 9 ? d.slice(d.length - 9) : d
    }

    // Contact matching the number currently in the dialer, if any.
    readonly property var dialMatchedContact: {
        const d = digits(dialInput.text)
        if (d.length < 3) return null
        for (let i = 0; i < contacts.length; i++) {
            const c = contacts[i]
            const nums = c.numbers || []
            for (let j = 0; j < nums.length; j++) {
                if (digits(nums[j].number) === d)
                    return { name: c.name, label: nums[j].label || "" }
            }
        }
        return null
    }

    // A stable color for a contact (in Bloom).
    function hueOf(name) {
        let h = 0
        for (let i = 0; i < name.length; i++)
            h = (h * 31 + name.charCodeAt(i)) % 360
        return h / 360
    }

    // "1:05" or "42s" for a completed call's duration.
    function formatDuration(seconds) {
        if (!seconds || seconds <= 0) return ""
        return seconds >= 60 ? Format.clock(seconds) : qsTr("%1s").arg(seconds)
    }

    function placeCall(number) {
        const n = (number || "").trim()
        if (n.length === 0 || !PhoneCall.canDial || PhoneCall.dialing)
            return
        PhoneCall.dial(n)
    }

    function startText(number, name) {
        const n = (number || "").trim()
        if (n.length === 0)
            return
        page.textRequested(n, name || "")
    }

    function consumePendingDial() {
        if (AppController.pendingDial.length > 0) {
            dialInput.text = AppController.pendingDial
            AppController.pendingDial = ""
        }
    }

    // With this phone's calls listed already, they're read again once the
    // switch to the page is over: a list that changes in its fade holds it up.
    property string readFor: ""
    property bool readAgain: false
    function load() {
        readAgain = active && !settled && readFor === deviceId && callLog.length > 0
        if (!readAgain)
            read()
        consumePendingDial()
    }
    function read() {
        readAgain = false
        if (!active || deviceId.length === 0)
            return
        readFor = deviceId
        PhoneCall.open(deviceId)
    }
    onSettledChanged: if (settled && readAgain) read()

    Connections {
        target: AppController
        function onPendingDialChanged() { page.consumePendingDial() }
    }

    onActiveChanged: if (active) load()
    Component.onCompleted: {
        recentModel.sync(shownCalls)
        syncContacts()
        load()
    }
    onDeviceIdChanged: {
        selectedContact = null
        // Another phone's contacts: the last search doesn't apply. A typed
        // number stays, to call it from this phone.
        search.text = ""
        load()
    }

    visible: active

    Shortcut {
        sequences: [StandardKey.Find]
        enabled: page.active && page.deviceId.length > 0
        onActivated: search.forceActiveFocus()
    }
    Shortcut {
        sequence: "Esc"
        enabled: page.active && !ModalStack.top(page.Window.window) && (page.selectedContact !== null || search.text.length > 0)
        onActivated: {
            if (search.text.length > 0)
                search.text = ""
            else
                page.selectedContact = null
        }
    }

    // An iPhone gives no app its calls. A PC gets them over Bluetooth, once
    // that's set up.
    readonly property var callsFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
        ? AppController.featureState(page.deviceId, "calls.log") : ({})
    readonly property var contactsFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
        ? AppController.featureState(page.deviceId, "contacts.read") : ({})
    // Its contacts can be here without its calls.
    readonly property bool callsNeedBluetooth: Iphone.needsBluetooth(callsFeature)
    readonly property bool noCalls: Iphone.out(callsFeature) || callsNeedBluetooth
    readonly property bool notHere: Iphone.out(callsFeature) && Iphone.out(contactsFeature)
    readonly property var textsFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
        ? AppController.featureState(page.deviceId, "messages.sms") : ({})
    readonly property bool noTexts: Iphone.out(textsFeature) || Iphone.needsBluetooth(textsFeature)
    // Its calls can be seen without being able to call from here.
    readonly property bool noDial: noCalls || (AppController.capsRevision >= 0 && page.deviceId.length > 0
        && Iphone.out(AppController.featureState(page.deviceId, "calls.dial")))
    readonly property string shownTab: noCalls ? "contacts" : tab
    readonly property bool asleep: Iphone.asleep(page.deviceId)
    readonly property bool phoneOffline: page.deviceId.length === 0 || page.notHere
        || ((page.noCalls || PhoneCall.logStatus === "offline") && PhoneCall.contactsStatus === "offline"
            && page.callLog.length === 0 && page.contacts.length === 0)

    // ---- No phone paired, or phone offline with nothing cached ----
    EmptyState {
        visible: page.phoneOffline
        iconPath: Icons.call
        title: page.deviceId.length === 0 ? qsTr("Call from your PC")
            : page.notHere ? Iphone.title(page.callsFeature)
            : page.asleep ? Iphone.asleepTitle(page.deviceName)
            : qsTr("%1 isn't connected").arg(page.deviceName)
        body: page.deviceId.length === 0 ? qsTr("Pair your phone to see calls and contacts.")
            : page.notHere ? qsTr("NectarLink can't show an iPhone's calls on this PC yet.")
            : page.asleep ? Iphone.wakeHint(page.deviceName)
            : ""
        offline: page.deviceId.length > 0 && !page.notHere && !page.asleep
    }

    // ---- Left pane: Recent calls and Contacts ----
    Item {
        id: list
        anchors.left: parent.left
        visible: !page.phoneOffline
        width: Math.min(370, Math.max(280, page.width * 0.36))
        height: parent.height

        Item {
            id: listHeader
            width: parent.width
            height: 56
            Txt {
                objectName: "contactsOnly"
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.verticalCenter: parent.verticalCenter
                visible: page.noCalls
                role: "title"
                text: qsTr("Contacts")
            }
            Segmented {
                anchors.left: parent.left
                anchors.leftMargin: 16
                anchors.verticalCenter: parent.verticalCenter
                visible: !page.noCalls
                options: [
                    { value: "recent", label: qsTr("Recent") },
                    { value: "contacts", label: qsTr("Contacts") }
                ]
                value: page.tab
                onPicked: (v) => page.tab = v
            }
            IconButton {
                anchors.right: parent.right
                anchors.rightMargin: 10
                anchors.verticalCenter: parent.verticalCenter
                iconPath: Icons.refresh
                label: qsTr("Refresh")
                enabled: PhoneCall.logStatus !== "loading" && PhoneCall.contactsStatus !== "loading"
                onClicked: PhoneCall.refresh()
            }
        }

        // Search: by name or number.
        Rectangle {
            id: searchBox
            anchors.top: listHeader.bottom
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.leftMargin: 16
            anchors.rightMargin: 16
            height: 38
            radius: Theme.graphite ? Theme.radiusSm : height / 2
            color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.pageFill(Theme.surfaceContainerHighest))
            border.width: search.activeFocus ? 2 : (Theme.graphite || Theme.glass ? 1 : 0)
            border.color: search.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
            Icon {
                id: searchIcon
                anchors.left: parent.left
                anchors.leftMargin: 12
                anchors.verticalCenter: parent.verticalCenter
                size: 18
                name: Icons.search
                color: Theme.surfaceContentVariant
            }
            Field {
                id: search
                objectName: "callsSearch"
                anchors.left: searchIcon.right
                anchors.leftMargin: 8
                anchors.right: clearSearch.left
                anchors.verticalCenter: parent.verticalCenter
                Accessible.name: page.shownTab === "recent" ? qsTr("Search calls") : qsTr("Search contacts")
                Keys.onEscapePressed: (event) => {
                    event.accepted = text.length > 0
                    text = ""
                }
                hint: page.shownTab === "recent" ? qsTr("Search calls") : qsTr("Search contacts")
            }
            IconButton {
                id: clearSearch
                anchors.right: parent.right
                anchors.rightMargin: 2
                anchors.verticalCenter: parent.verticalCenter
                width: 32; height: 32
                visible: search.text.length > 0
                iconPath: Icons.close
                label: qsTr("Clear search")
                onClicked: search.text = ""
            }
        }

        // ---- Recent calls tab ----
        Item {
            anchors.top: searchBox.bottom
            anchors.topMargin: 8
            anchors.bottom: parent.bottom
            width: parent.width
            visible: page.shownTab === "recent"
            Glide { id: recentTurn; objectName: "recentTurn" }

            Spinner {
                anchors.centerIn: parent
                visible: PhoneCall.logStatus === "loading" && page.callLog.length === 0
            }

            // Permission / toggle / error state for call log.
            EmptyState {
                visible: page.callLog.length === 0 && PhoneCall.logStatus !== "loading" && PhoneCall.logStatus !== "ready"
                iconPath: Icons.call
                title: PhoneCall.logStatus === "off" ? qsTr("Calls are off for %1").arg(page.deviceName)
                    : PhoneCall.logStatus === "unsupported" ? qsTr("Allow call log on %1").arg(page.deviceName)
                    : PhoneCall.logStatus === "offline" ? qsTr("%1 isn't connected").arg(page.deviceName)
                    : qsTr("Couldn't load recent calls")
                body: PhoneCall.logStatus === "off" ? qsTr("Turn on Calls in Settings.")
                    : ""
                needs: PhoneCall.logStatus === "unsupported" && AppController.capsRevision >= 0
                    ? AppController.featureState(page.deviceId, "calls.log") : ({})
                offline: PhoneCall.logStatus === "offline"
                actionText: PhoneCall.logStatus === "failed" ? qsTr("Try again") : ""
                onAction: PhoneCall.refresh()
            }

            ScrollRail { flick: recentList }
            ListView {
                id: recentList
                objectName: "recentList"
                anchors.fill: parent
                visible: page.callLog.length > 0 || PhoneCall.logStatus === "ready"
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                reuseItems: true
                cacheBuffer: 480
                model: recentModel
                property bool livens: false
                property string shownQuery: ""
                remove: RowLeaves { on: recentList.livens }
                onAtYEndChanged: if (atYEnd && PhoneCall.moreLog && count > 0) PhoneCall.loadOlder()
                delegate: CallRow {
                    Glide { id: callGlide; moves: recentList.livens }
                    ListView.onAdd: if (recentList.livens) callGlide.come(0, Theme.rowTravel)
                    ListView.onPooled: callGlide.aside(index < 0)
                    ListView.onReused: callGlide.anew()
                    width: recentList.width
                    required property string json
                    required property int index
                    entry: JSON.parse(json)
                    // One that's leaving (-1) heads no day.
                    previous: index < 0 ? entry : index > 0 ? page.shownCalls[index - 1] : null
                }
                footer: Item {
                    width: recentList.width
                    height: PhoneCall.loadingOlder ? 44 : 0
                    Spinner { anchors.centerIn: parent; visible: PhoneCall.loadingOlder }
                }
                Txt {
                    anchors.centerIn: parent
                    visible: PhoneCall.logStatus === "ready" && page.shownCalls.length === 0
                    role: "body"
                    muted: true
                    text: page.searching && PhoneCall.loadingOlder ? qsTr("Looking through older calls…")
                        : page.query.length > 0 ? qsTr("No calls match.") : qsTr("No recent calls.")
                }
            }
        }

        // ---- Contacts tab ----
        Item {
            anchors.top: searchBox.bottom
            anchors.topMargin: 8
            anchors.bottom: parent.bottom
            width: parent.width
            visible: page.shownTab === "contacts"
            Glide { id: contactsTurn; objectName: "contactsTurn" }

            Spinner {
                anchors.centerIn: parent
                visible: PhoneCall.contactsStatus === "loading" && page.contacts.length === 0
            }

            // Permission / toggle / error state for contacts.
            EmptyState {
                visible: page.contacts.length === 0 && PhoneCall.contactsStatus !== "loading" && PhoneCall.contactsStatus !== "ready"
                iconPath: Icons.person
                title: PhoneCall.contactsStatus === "off" ? qsTr("Contacts are off for %1").arg(page.deviceName)
                    : PhoneCall.contactsStatus === "unsupported" ? qsTr("Allow contacts on %1").arg(page.deviceName)
                    : PhoneCall.contactsStatus === "offline" ? qsTr("%1 isn't connected").arg(page.deviceName)
                    : qsTr("Couldn't load contacts")
                body: PhoneCall.contactsStatus === "off" ? qsTr("Turn on Contacts in Settings.")
                    : ""
                needs: PhoneCall.contactsStatus === "unsupported" && AppController.capsRevision >= 0
                    ? AppController.featureState(page.deviceId, "contacts.read") : ({})
                offline: PhoneCall.contactsStatus === "offline"
                actionText: PhoneCall.contactsStatus === "failed" ? qsTr("Try again") : ""
                onAction: PhoneCall.refresh()
            }

            ListView {
                id: contactList
                objectName: "contactList"
                property bool livens: false
                property string shownQuery: ""
                remove: RowLeaves { on: contactList.livens }
                anchors.fill: parent
                visible: page.contacts.length > 0 || PhoneCall.contactsStatus === "ready"
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                reuseItems: true
                cacheBuffer: 480
                model: contactModel
                delegate: ContactRow {
                    required property string json
                    required property int index
                    Glide { id: contactGlide; moves: contactList.livens }
                    ListView.onAdd: if (contactList.livens) contactGlide.come(0, Theme.rowTravel)
                    ListView.onPooled: contactGlide.aside(index < 0)
                    ListView.onReused: contactGlide.anew()
                    width: contactList.width
                    contact: JSON.parse(json).contact
                    previous: index < 0 ? contact : index > 0 ? page.shownContacts[index - 1] : null
                }
                Txt {
                    anchors.centerIn: parent
                    visible: PhoneCall.contactsStatus === "ready" && page.shownContacts.length === 0
                    role: "body"
                    muted: true
                    text: page.query.length > 0 ? qsTr("No contacts match.") : qsTr("No contacts on this phone.")
                }
            }
            ScrollRail { flick: contactList }
        }

        Divider { anchors.right: parent.right; width: 1; height: parent.height }
    }

    // ---- Right pane: Active call, selected contact, and keypad dialer ----
    ScrollRail { flick: rightPane }
    Flickable {
        id: rightPane
        visible: !page.phoneOffline
        anchors.left: list.right
        anchors.right: parent.right
        height: parent.height
        contentHeight: Math.max(height, rightColumn.height + Theme.pageTop + Theme.contentPadding)
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        // It stays in the middle as cards come and go, with them on their way.
        Glide { item: rightColumn }
        Column {
            id: rightColumn
            objectName: "callsColumn"
            width: Math.min(380, rightPane.width - Theme.contentPadding * 2)
            x: Math.max(Theme.contentPadding, (rightPane.width - width) / 2)
            y: Math.max(Theme.pageTop, (rightPane.height - height) / 2)
            spacing: 16
            Glides {}

            // Active call on the phone (reuses CallCard).
            CallCard {
                width: parent.width
                visible: PhoneCall.active && PhoneCall.device === page.deviceId
            }

            // An app's voice chat on the phone, to move here.
            VoiceChatCard {
                width: parent.width
                visible: PhoneCall.device === page.deviceId && PhoneCall.voiceChatStatus !== "off"
            }

            // Selected contact details (when a contact with one or more numbers is clicked).
            Card {
                id: contactDetailCard
                width: parent.width
                visible: page.selectedContact !== null
                Column {
                    width: parent.width
                    spacing: 10
                    Item {
                        width: parent.width
                        height: 44
                        Item {
                            id: detailAvatar
                            anchors.left: parent.left
                            width: 40; height: 40
                            anchors.verticalCenter: parent.verticalCenter
                            Avatar {
                                anchors.fill: parent
                                photo: page.selectedContact ? page.selectedContact.photo || "" : ""
                                name: page.selectedContact ? page.selectedContact.name : ""
                                hue: page.selectedContact ? page.hueOf(page.selectedContact.name) : -1
                            }
                        }
                        Column {
                            anchors.left: detailAvatar.right
                            anchors.leftMargin: 12
                            anchors.right: closeDetail.left
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2
                            Row {
                                id: detailName
                                width: parent.width
                                spacing: 6
                                Txt {
                                    width: Math.min(implicitWidth, detailName.width
                                        - (page.selectedContact && page.selectedContact.starred ? 22 : 0))
                                    text: page.selectedContact ? page.selectedContact.name : ""
                                    role: "title"
                                    elide: Text.ElideRight
                                }
                                Icon {
                                    anchors.verticalCenter: parent.verticalCenter
                                    visible: !!(page.selectedContact && page.selectedContact.starred)
                                    size: 16
                                    name: Icons.star
                                    color: Theme.primary
                                }
                            }
                        }
                        IconButton {
                            id: closeDetail
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            width: 32; height: 32
                            iconPath: Icons.close
                            label: qsTr("Close contact")
                            onClicked: page.selectedContact = null
                        }
                    }

                    Repeater {
                        model: page.selectedContact ? (page.selectedContact.numbers || []) : []
                        delegate: Item {
                            id: numRow
                            required property var modelData
                            width: parent.width
                            height: 44
                            Column {
                                anchors.left: parent.left
                                anchors.right: numActions.left
                                anchors.rightMargin: 8
                                anchors.verticalCenter: parent.verticalCenter
                                Txt {
                                    width: parent.width
                                    text: numRow.modelData.number
                                    role: "body"
                                    elide: Text.ElideRight
                                }
                                Txt {
                                    width: parent.width
                                    visible: (numRow.modelData.label || "").length > 0
                                    text: numRow.modelData.label || ""
                                    role: "caption"
                                    muted: true
                                    elide: Text.ElideRight
                                }
                            }
                            Row {
                                id: numActions
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                spacing: 4
                                IconButton {
                                    width: 34; height: 34
                                    iconPath: Icons.copy
                                    label: qsTr("Copy number")
                                    onClicked: PhoneCall.copy(numRow.modelData.number)
                                }
                                IconButton {
                                    width: 34; height: 34
                                    visible: !page.noTexts
                                    iconPath: Icons.messages
                                    label: qsTr("Text %1").arg(numRow.modelData.number)
                                    onClicked: page.startText(numRow.modelData.number, page.selectedContact ? page.selectedContact.name : "")
                                }
                                IconButton {
                                    width: 34; height: 34
                                    visible: !page.noDial
                                    tonal: true
                                    enabled: PhoneCall.canDial && !PhoneCall.dialing
                                    iconPath: Icons.call
                                    label: qsTr("Call %1").arg(numRow.modelData.number)
                                    onClicked: {
                                        dialInput.text = numRow.modelData.number
                                        page.placeCall(numRow.modelData.number)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Txt {
                width: parent.width
                visible: page.noDial && page.selectedContact === null
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
                role: "bodySmall"
                muted: true
                text: qsTr("Choose a contact to see their numbers.")
            }

            LockChip {
                objectName: "callsBluetooth"
                anchors.horizontalCenter: parent.horizontalCenter
                visible: page.callsNeedBluetooth && page.selectedContact === null
                maxWidth: 360
                feature: page.callsFeature
                deviceId: page.deviceId
            }

            // ---- Dialer / Keypad ----
            Card {
                id: dialerCard
                objectName: "dialer"
                width: parent.width
                visible: !page.noDial

                readonly property var dialFeature: AppController.capsRevision >= 0 && page.deviceId.length > 0
                    ? AppController.featureState(page.deviceId, "calls.dial") : ({})

                Column {
                    width: parent.width
                    spacing: 14
                    Glides {}

                    // Number entry box + backspace.
                    Rectangle {
                        width: parent.width
                        height: dialMatch.visible ? 64 : 52
                        radius: Theme.graphite ? Theme.radiusSm : Theme.radiusLg
                        color: Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHighest)
                        border.width: dialInput.activeFocus ? 2 : (Theme.graphite || Theme.glass ? 1 : 0)
                        border.color: dialInput.activeFocus ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)

                        Column {
                            anchors.left: parent.left
                            anchors.leftMargin: 16
                            anchors.right: backspaceButton.visible ? backspaceButton.left : parent.right
                            anchors.rightMargin: 8
                            anchors.verticalCenter: parent.verticalCenter
                            spacing: 2

                            Field {
                                id: dialInput
                                width: parent.width
                                horizontalAlignment: TextInput.AlignHCenter
                                font.family: Theme.fontMono
                                font.pixelSize: Theme.textPx(20)
                                font.weight: 600
                                inputMethodHints: Qt.ImhDialableCharactersOnly
                                Accessible.name: qsTr("Phone number to call")
                                Keys.onReturnPressed: page.placeCall(dialInput.text)
                                Keys.onEnterPressed: page.placeCall(dialInput.text)
                                hint: qsTr("Enter a number")
                            }
                            Txt {
                                id: dialMatch
                                width: parent.width
                                horizontalAlignment: Text.AlignHCenter
                                visible: page.dialMatchedContact !== null
                                role: "caption"
                                color: Theme.primary
                                elide: Text.ElideRight
                                text: page.dialMatchedContact
                                    ? (page.dialMatchedContact.label.length > 0
                                        ? page.dialMatchedContact.name + " · " + page.dialMatchedContact.label
                                        : page.dialMatchedContact.name)
                                    : ""
                            }
                        }

                        IconButton {
                            id: backspaceButton
                            anchors.right: parent.right
                            anchors.rightMargin: 6
                            anchors.verticalCenter: parent.verticalCenter
                            width: 36; height: 36
                            visible: dialInput.text.length > 0
                            iconPath: Icons.backspace
                            label: qsTr("Backspace")
                            onClicked: dialInput.text = dialInput.text.slice(0, -1)
                        }
                    }

                    // 3x4 telephone keypad.
                    Grid {
                        anchors.horizontalCenter: parent.horizontalCenter
                        columns: 3
                        columnSpacing: 12
                        rowSpacing: 10
                        // Phone keys are in the same places in every language.
                        LayoutMirroring.enabled: false
                        LayoutMirroring.childrenInherit: true
                        Repeater {
                            model: [
                                { digit: "1", sub: "" },
                                { digit: "2", sub: "ABC" },
                                { digit: "3", sub: "DEF" },
                                { digit: "4", sub: "GHI" },
                                { digit: "5", sub: "JKL" },
                                { digit: "6", sub: "MNO" },
                                { digit: "7", sub: "PQRS" },
                                { digit: "8", sub: "TUV" },
                                { digit: "9", sub: "WXYZ" },
                                { digit: "*", sub: "" },
                                { digit: "0", sub: "+" },
                                { digit: "#", sub: "" }
                            ]
                            delegate: Rectangle {
                                id: padKey
                                required property var modelData
                                width: 84; height: 50
                                radius: Theme.pill(height)
                                activeFocusOnTab: true
                                color: padTap.pressed
                                    ? Theme.secondaryContainer
                                    : padHover.hovered
                                      ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, Theme.glass ? 0.14 : 0.08)
                                      : (Theme.graphite ? "transparent" : (Theme.glass ? Theme.tileColor : Theme.surfaceContainerHigh))
                                border.width: Theme.focusVisible(padKey) ? 2 : (Theme.graphite || Theme.glass ? 1 : 0)
                                border.color: Theme.focusVisible(padKey) ? Theme.primary : (Theme.glass ? Theme.cardBorder : Theme.outlineVariant)
                                scale: padTap.pressed ? Theme.pressScale : 1
                                Lively on scale {}

                                // In a call a digit is a tone for the call (a PIN, say),
                                // not something to leave in the number box after it.
                                function tapDigit(ch) {
                                    if (PhoneCall.active && PhoneCall.controls)
                                        PhoneCall.press(ch)
                                    else
                                        dialInput.text = dialInput.text + ch
                                }

                                Keys.onPressed: (event) => {
                                    if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                                        tapDigit(modelData.digit)
                                        event.accepted = true
                                    }
                                }

                                Accessible.role: Accessible.Button
                                Accessible.name: modelData.sub.length > 0 ? modelData.digit + " " + modelData.sub : modelData.digit
                                Accessible.onPressAction: tapDigit(modelData.digit)

                                Column {
                                    anchors.centerIn: parent
                                    spacing: -2
                                    Txt {
                                        anchors.horizontalCenter: parent.horizontalCenter
                                        role: "title"
                                        size: 18
                                        text: padKey.modelData.digit
                                    }
                                    Txt {
                                        anchors.horizontalCenter: parent.horizontalCenter
                                        visible: padKey.modelData.sub.length > 0
                                        role: "caption"
                                        size: 9
                                        muted: true
                                        text: padKey.modelData.sub
                                    }
                                }
                                HoverHandler { id: padHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler {
                                    id: padTap
                                    onTapped: padKey.tapDigit(padKey.modelData.digit)
                                    onLongPressed: {
                                        if (padKey.modelData.digit === "0")
                                            padKey.tapDigit("+")
                                    }
                                }
                            }
                        }
                    }

                    // Call and Text buttons.
                    Row {
                        anchors.horizontalCenter: parent.horizontalCenter
                        spacing: 14

                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "tonal"
                            iconPath: Icons.messages
                            text: qsTr("Text")
                            enabled: dialInput.text.trim().length > 0
                            onClicked: page.startText(
                                dialInput.text,
                                page.dialMatchedContact ? page.dialMatchedContact.name : ""
                            )
                        }

                        Button {
                            anchors.verticalCenter: parent.verticalCenter
                            variant: "fill"
                            iconPath: Icons.call
                            text: PhoneCall.dialing ? qsTr("Calling…") : qsTr("Call")
                            enabled: dialInput.text.trim().length > 0 && PhoneCall.canDial && !PhoneCall.dialing
                            onClicked: page.placeCall(dialInput.text)
                        }

                        IconButton {
                            anchors.verticalCenter: parent.verticalCenter
                            visible: dialInput.text.length > 0
                            iconPath: Icons.close
                            label: qsTr("Clear number")
                            onClicked: dialInput.text = ""
                        }
                    }

                    // Which SIM calls go out on, when the phone has more than one
                    // (otherwise Android asks on the phone, where nobody sees it).
                    // Stays on one row when the label and options fit inside the card;
                    // otherwise puts the label above and wraps the options to fit.
                    Item {
                        id: simChoice
                        readonly property var sims: { try { return JSON.parse(PhoneCall.sims || "[]") } catch (e) { return [] } }
                        readonly property int inlineGap: Theme.space(5)
                        readonly property int stackGap: Theme.space(4)
                        readonly property bool fitsInline:
                            Math.ceil(callWithLabel.implicitWidth) + inlineGap + simSegmented.unwrappedWidth <= width
                        visible: sims.length > 1 && PhoneCall.canDial
                        width: parent.width
                        implicitHeight: fitsInline
                            ? Math.max(callWithLabel.implicitHeight, simSegmented.implicitHeight)
                            : callWithLabel.implicitHeight + stackGap + simSegmented.implicitHeight

                        Txt {
                            id: callWithLabel
                            text: qsTr("Call with")
                            role: "body"
                            muted: true
                            width: Math.min(Math.ceil(implicitWidth), simChoice.width)
                            horizontalAlignment: simChoice.fitsInline ? Text.AlignLeft : Text.AlignHCenter
                            // Inline, the label comes first: on the right in a
                            // right-to-left language.
                            readonly property real lead: Math.floor((simChoice.width - (width + simChoice.inlineGap + simSegmented.width)) / 2)
                            x: simChoice.fitsInline
                                ? (LayoutMirroring.enabled ? simChoice.width - lead - width : lead)
                                : Math.floor((simChoice.width - width) / 2)
                            y: simChoice.fitsInline
                                ? Math.round((simChoice.height - height) / 2)
                                : 0
                        }
                        Segmented {
                            id: simSegmented
                            maxWidth: simChoice.width
                            options: simChoice.sims.map(s => ({ value: s.id, label: s.label }))
                            value: PhoneCall.sim
                            onPicked: (v) => PhoneCall.chooseSim(v)
                            x: simChoice.fitsInline
                                ? (LayoutMirroring.enabled ? callWithLabel.x - simChoice.inlineGap - width
                                    : callWithLabel.x + callWithLabel.width + simChoice.inlineGap)
                                : Math.floor((simChoice.width - width) / 2)
                            y: simChoice.fitsInline
                                ? Math.round((simChoice.height - height) / 2)
                                : callWithLabel.implicitHeight + simChoice.stackGap
                        }
                    }

                    LockChip {
                        anchors.horizontalCenter: parent.horizontalCenter
                        visible: !PhoneCall.canDial && label.length > 0
                        feature: dialerCard.dialFeature
                    }
                }
            }

            // ---- Bluetooth HFP / PC call audio status banner ----
            Card {
                id: hfpBannerCard
                width: parent.width
                visible: !PhoneCall.active && PhoneCall.hfpDetail.length > 0 && !page.noCalls && !Iphone.is(page.deviceId)
                Column {
                    width: parent.width
                    spacing: 8
                    Row {
                        width: parent.width
                        spacing: 8
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            size: 18
                            name: Icons.speaker
                            color: PhoneCall.hfpConnected ? Theme.primary : Theme.surfaceContentVariant
                        }
                        Txt {
                            anchors.verticalCenter: parent.verticalCenter
                            role: "label"
                            text: PhoneCall.hfpConnected ? qsTr("PC call audio connected")
                                : PhoneCall.hfpAvailable ? qsTr("PC call audio ready")
                                : qsTr("PC call audio (Bluetooth)")
                        }
                    }
                    Txt {
                        width: parent.width
                        role: "caption"
                        muted: true
                        wrapMode: Text.WordWrap
                        text: PhoneCall.hfpDetail
                    }
                    Button {
                        visible: !PhoneCall.hfpConnected
                        variant: "tonal"
                        size: "sm"
                        text: PhoneCall.hfpAvailable ? qsTr("Connect PC audio") : qsTr("Open Bluetooth settings")
                        onClicked: {
                            if (PhoneCall.hfpAvailable)
                                PhoneCall.connectPcAudio()
                            else
                                PhoneCall.openBluetoothSettings()
                        }
                    }
                }
            }
        }
    }

    // ---- A row in the Recent calls list ----
    component CallRow: Item {
        id: row
        property var entry
        property var previous: null
        readonly property bool newDay: !previous || new Date(previous.date).toDateString() !== new Date(entry.date).toDateString()
        readonly property bool missed: entry.direction === "missed"
        // A withheld number comes with no number at all.
        readonly property string displayName: (entry.name && entry.name.length > 0) ? entry.name
            : entry.number.length > 0 ? entry.number : qsTr("Unknown caller")
        readonly property bool named: !!(entry.name && entry.name.length > 0 && !/^[\d+(#*]/.test(entry.name))
        readonly property string durText: page.formatDuration(entry.duration)
        readonly property string dirLabel: entry.direction === "missed" ? qsTr("Missed")
            : entry.direction === "outgoing" ? qsTr("Outgoing")
            : entry.direction === "rejected" ? qsTr("Declined")
            : qsTr("Incoming")

        height: dayHeader.height + 68
        activeFocusOnTab: true
        Accessible.role: Accessible.ListItem
        Accessible.name: displayName + ", " + dirLabel + ", " + Format.shortTime(entry.date)
        Accessible.onPressAction: selectCall()

        function selectCall() {
            dialInput.text = entry.number
        }

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                selectCall()
                event.accepted = true
            }
        }

        // Day separator ("Today", "Yesterday", date).
        Txt {
            id: dayHeader
            width: parent.width
            // Its own height: one worked out from implicitHeight is a binding loop,
            // as text that can be cut short measures itself by its height.
            height: row.newDay ? undefined : 0
            visible: row.newDay
            topPadding: 19
            bottomPadding: 9
            // Both, as Qt doesn't mirror a text's padding.
            leftPadding: 20
            rightPadding: 20
            role: "label"
            muted: true
            text: row.newDay ? Format.day(row.entry.date) : ""
        }

        Item {
            anchors.top: dayHeader.bottom
            width: parent.width
            height: 68

            Rectangle {
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                radius: Theme.radiusLg
                color: callHover.hovered
                    ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                    : "transparent"
                border.width: Theme.focusVisible(row) ? 2 : 0
                border.color: Theme.primary
            }

            Item {
                id: callFace
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.verticalCenter: parent.verticalCenter
                width: 40; height: 40
                Avatar {
                    anchors.fill: parent
                    photo: row.entry.photo || ""
                    name: row.named ? row.displayName : ""
                    iconPath: row.named ? "" : Icons.person
                    hue: row.named ? page.hueOf(row.displayName) : -1
                    emphasized: row.missed
                }
            }

            Column {
                anchors.left: callFace.right
                anchors.leftMargin: 12
                anchors.right: callRowActions.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                Txt {
                    width: parent.width
                    text: row.displayName
                    role: "body"
                    weight: row.missed ? 650 : 500
                    color: row.missed ? Theme.error : Theme.surfaceContent
                    elide: Text.ElideRight
                }

                Row {
                    width: parent.width
                    spacing: 5
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        size: 16
                        name: row.missed ? Icons.callMissed
                            : row.entry.direction === "outgoing" ? Icons.callOutgoing
                            : Icons.callIncoming
                        stroke: 2
                        color: row.missed ? Theme.error : Theme.surfaceContentVariant
                    }
                    Txt {
                        width: parent.width - 21
                        role: "bodySmall"
                        color: row.missed ? Theme.error : Theme.surfaceContentVariant
                        elide: Text.ElideRight
                        text: {
                            const parts = [row.dirLabel]
                            if (row.durText.length > 0)
                                parts.push(row.durText)
                            parts.push(Format.shortTime(row.entry.date))
                            return parts.join(" · ")
                        }
                    }
                }
            }

            Row {
                id: callRowActions
                anchors.right: parent.right
                anchors.rightMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2
                IconButton {
                    width: 34; height: 34
                    iconPath: Icons.messages
                    enabled: row.entry.number.length > 0
                    label: qsTr("Text %1").arg(row.displayName)
                    onClicked: page.startText(row.entry.number, row.entry.name || "")
                }
                IconButton {
                    width: 34; height: 34
                    tonal: callHover.hovered
                    enabled: PhoneCall.canDial && !PhoneCall.dialing && row.entry.number.length > 0
                    iconPath: Icons.call
                    label: qsTr("Call %1").arg(row.displayName)
                    onClicked: {
                        dialInput.text = row.entry.number
                        page.placeCall(row.entry.number)
                    }
                }
            }

            HoverHandler { id: callHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: row.selectCall() }
        }
    }

    // ---- A row in the Contacts list ----
    component ContactRow: Item {
        id: crow
        property var contact
        property var previous: null
        readonly property var primaryEntry: (contact.numbers && contact.numbers.length > 0) ? contact.numbers[0] : null
        readonly property string primaryNumber: primaryEntry ? primaryEntry.number : ""
        readonly property string primaryLabel: primaryEntry && primaryEntry.label ? primaryEntry.label : ""
        readonly property bool selected: page.selectedContact !== null && page.selectedContact.id === contact.id
        // Section header ("Favorites" / "All contacts") when not filtering.
        readonly property bool showSection: page.query.length === 0
            && (!previous || previous.starred !== contact.starred)

        height: sectionLabel.height + 68
        activeFocusOnTab: true
        Accessible.role: Accessible.ListItem
        Accessible.name: contact.name + (primaryNumber.length > 0 ? ", " + primaryNumber : "")
        Accessible.onPressAction: pickContact()

        function pickContact() {
            page.selectedContact = contact
            if (primaryNumber.length > 0)
                dialInput.text = primaryNumber
        }

        Keys.onPressed: (event) => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                pickContact()
                event.accepted = true
            }
        }

        Row {
            id: sectionLabel
            anchors.left: parent.left
            anchors.leftMargin: 20
            height: crow.showSection ? 28 : 0
            visible: crow.showSection
            spacing: 6
            Icon {
                anchors.verticalCenter: parent.verticalCenter
                visible: !!crow.contact.starred
                size: 16
                name: Icons.star
                color: Theme.primary
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                role: "label"
                muted: true
                text: crow.contact.starred ? qsTr("Favorites") : qsTr("Contacts")
            }
        }

        Item {
            anchors.top: sectionLabel.bottom
            width: parent.width
            height: 68

            Rectangle {
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                radius: Theme.radiusLg
                color: crow.selected ? Theme.pageFill(Theme.secondaryContainer)
                    : contactHover.hovered ? Qt.rgba(Theme.surfaceContent.r, Theme.surfaceContent.g, Theme.surfaceContent.b, 0.06)
                    : "transparent"
                border.width: Theme.focusVisible(crow) ? 2 : 0
                border.color: Theme.primary
            }

            Item {
                id: contactFace
                anchors.left: parent.left
                anchors.leftMargin: 20
                anchors.verticalCenter: parent.verticalCenter
                width: 40; height: 40
                Avatar {
                    anchors.fill: parent
                    photo: crow.contact.photo || ""
                    name: crow.contact.name
                    hue: page.hueOf(crow.contact.name)
                    emphasized: !!crow.contact.starred
                }
            }

            Column {
                anchors.left: contactFace.right
                anchors.leftMargin: 12
                anchors.right: contactActions.left
                anchors.rightMargin: 8
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2

                Row {
                    width: parent.width
                    spacing: 6
                    Txt {
                        width: Math.min(implicitWidth, parent.width - (crow.contact.starred ? 20 : 0))
                        text: crow.contact.name
                        role: "body"
                        weight: 500
                        elide: Text.ElideRight
                    }
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: !!crow.contact.starred
                        size: 16
                        name: Icons.star
                        color: Theme.primary
                    }
                }

                Txt {
                    width: parent.width
                    role: "bodySmall"
                    muted: true
                    elide: Text.ElideRight
                    text: {
                        const parts = []
                        if (crow.primaryLabel.length > 0)
                            parts.push(crow.primaryLabel)
                        if (crow.primaryNumber.length > 0)
                            parts.push(crow.primaryNumber)
                        const extra = (crow.contact.numbers ? crow.contact.numbers.length : 0) - 1
                        if (extra > 0)
                            parts.push(qsTr("+%n more", "", extra))
                        return parts.join(" · ")
                    }
                }
            }

            Row {
                id: contactActions
                anchors.right: parent.right
                anchors.rightMargin: 14
                anchors.verticalCenter: parent.verticalCenter
                spacing: 2
                IconButton {
                    width: 34; height: 34
                    visible: crow.primaryNumber.length > 0 && !page.noTexts
                    iconPath: Icons.messages
                    label: qsTr("Text %1").arg(crow.contact.name)
                    onClicked: page.startText(crow.primaryNumber, crow.contact.name)
                }
                IconButton {
                    width: 34; height: 34
                    visible: crow.primaryNumber.length > 0 && !page.noDial
                    tonal: contactHover.hovered
                    enabled: PhoneCall.canDial && !PhoneCall.dialing
                    iconPath: Icons.call
                    label: qsTr("Call %1").arg(crow.contact.name)
                    onClicked: {
                        dialInput.text = crow.primaryNumber
                        page.placeCall(crow.primaryNumber)
                    }
                }
            }

            HoverHandler { id: contactHover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: crow.pickContact() }
        }
    }
}
