# Changelog

Format: [Better Changelogs](https://github.com/NullAngst/Better_Changelogs)

## 2026.12.27 - Changelog matches the current Better Changelogs rules

* Added a link to the release in the header of every version that's still on GitHub.
* Added an entry for V4.0.0, which was only a line under V3.9.0.
* Changed old entries to one change per line, each starting with what kind of change it is. Breaking changes and security fixes have their labels and come first.
* Changed old headers to a few plain words, without brackets and slashes.
* Changed the release steps in Releases_Readme.md to cover test releases, the link, and updates that went in between two releases.

Why: The rules got links and test releases today, and everything up to v4.4.0 was still written the old way.

## 2026.12.26 - v5.3.0 - A Minimal Mini Player, and the whole app gone through - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v5.3.0)

* SECURITY: Fixed somebody who controls your player being able to have a saved server password or a ListenBrainz token sent to an address of their own. Pairing works as it did, and so does everything on 5.1.0 and 5.2.0.
* SECURITY: Fixed the address of the sound sent to a Chromecast or a DLNA device being one somebody else on the network could guess.
* SECURITY: Fixed a server's login going along when the server sent the app on to another address.
* SECURITY: Fixed HTTPS streams playing without a look at the server's certificate in builds with FFmpeg older than 9.
* SECURITY: Fixed web pages being able to use up a computer's tries at pairing with a player.
* Added Mini Player in Settings, under Appearance, with Normal and Minimal. Normal is the one you know. Minimal is one flat color taken from the cover, a big cover and a few big buttons, with the queue and the lyrics a tap away in place of the cover. The remote button and the rest are along the bottom. On a phone and in a small window it's what Now Playing looks like too.
* Added the length of each song to Up next.
* Changed Up next in the Library and Record Wall layouts to work like the one in the Mini Player. The song playing is on top, what comes after it is below, and a song leaves the list once it has played. Back still goes to it, and Back To in the Mini Player still lists what played. Classic's Queue shows the whole queue as before.
* Changed the line under Up next to count what's still to come, and how long that takes.
* Changed picking and moving songs in Up next to stay within what it shows. Nothing can be moved above the song playing, and Pick all leaves out what has played.
* Changed unsubscribing from a podcast to delete its downloads, which nothing listed any more.
* Changed plays and hearts for a server's songs to wait while the server is away, and go to it when it's back.
* Changed covers on high resolution screens to be sharp.
* Changed the terminal app's help to scroll, and `h` and `l` to step a value in Settings, the EQ and the amp. `l` gave a heart to the song playing there.
* Fixed adding the same server twice, which could keep the app from starting again.
* Fixed a new password for a server not being used, Plex that couldn't be signed in to again, and one refused login parking a server until the next start.
* Fixed a damaged podcast feed crashing the app at every start.
* Fixed broken or hostile answers from a server, a podcast or a device filling up the memory.
* Fixed servers with big libraries that could be listed without end, or lose albums when they changed during a sync.
* Fixed songs kept from a server after half a conversion, which stayed broken for good, and songs replaced on the server that went on playing the old file.
* Fixed a song from a server ending early after one dropped connection, or when the disk filled up.
* Fixed changes to a server playlist undoing what somebody else had changed in it.
* Fixed radio stations that don't answer holding up everything you play next.
* Fixed podcast episodes marked as played too early, two episodes sharing one file, and episode downloads forgotten when you quit.
* Fixed scans stopping at a file with old or damaged tags, and a song with a damaged Opus header taking the library down.
* Fixed a drive that's unplugged during a scan emptying its part of the library.
* Fixed the window freezing while a playlist is imported into a big library, and the processor kept busy when thousands of files change at once.
* Fixed playlist changes that lost songs added elsewhere in the meantime, and M3U files with accents or `..` in them that didn't find their songs.
* Fixed tags on songs with long file names, which couldn't be saved.
* Fixed picking another bit-perfect device, which did nothing until the next song with another format.
* Fixed losing your place in a song when the sound card is taken or switched off. It's paused where it was, and Play tries again.
* Fixed bit-perfect playing leaving the sound card's own volume turned down after you quit.
* Fixed Play next and Shuffle going by the old song while a new one was still opening.
* Fixed the end of the last song being cut off on Android, and a USB DAC that stayed taken after a long pause.
* Fixed a device you play on that goes away sending the song back to its start.
* Fixed a TV or player that never fetches the music, or whose sound card doesn't work, showing as playing in silence. It says so now.
* Fixed PatinaPlayer stopping somebody else's music on a DLNA device.
* Fixed the sound not coming back to a device that controls a player when it was out of reach for a while.
* Fixed other sounds on an Android phone stopping music that plays on a TV.
* Fixed two devices of the same name, where only one could be picked.
* Fixed menus and pickers acting on another song when the list moved under them.
* Fixed dragging a song in a playlist in Library and Record Wall, which put it a row or more off.
* Fixed keys acting on a list hidden behind the lyrics or a menu, and doing nothing after you picked a rating.
* Fixed the arrow keys moving the selection out of view in Settings, the EQ and the amp.
* Fixed covers flickering on the Record Wall at 4K, and an album's songs being out of reach with a phone on its side.
* Fixed an empty space above every page on a phone while you control another player.
* Fixed windows and boxes that didn't fit a low or narrow window, such as the smart playlist editor.
* Fixed black menus and scroll bars you couldn't see in the light themes, and text that was too faint to read.
* Fixed the colors flashing back to the theme's for a moment between two songs.
* Fixed the wrong question when you turn on a server's own scrobbling. It asked about bit-perfect.

Why: This version is meant to stay for a while, so every part of the app was read and tried again before it: how it plays, scans and streams, how it talks to servers and to other players, and every page of it. Most of what came up only happens when something goes wrong, like a drive that's pulled out or a server that drops off. Those are the times a music player should just carry on. Minimal is there because the Mini Player has a lot on it, and sometimes all you want is the cover and a big pause button.

## 2026.12.26 - v5.2.0 - Streaming that survives bad Wi-Fi, and a bug hunt through the whole player - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v5.2.0)

* Fixed streaming to the device that controls a player, which made the remote control flaky. A few seconds of bad Wi-Fi were enough for the player to give up on that device and take the sound back, and it never returned. It waits longer than the other one tries now, goes on where it was, and gives the sound back if the device returns within two minutes. Update both devices to get all of it. One on 5.1.0 still works with this one.
* Fixed Play on a device giving up and starting over on a slow network, and losing sound when it did.
* Changed how sound goes to another PatinaPlayer: a few seconds are kept ready there, up from a third of a second, so a short dropout isn't heard. Pause, skip and volume are still heard almost at once. EQ changes take a few seconds.
* Fixed phones falling asleep while they play for, or on, another device. The app keeps the phone and its Wi-Fi awake while that's going on, and for ten minutes after a pause.
* Fixed the Android app crashing when another device pressed Play, or a call ended, while it was in the background, and when it took over a paused player.
* Added a notification, lock screen buttons and a pause for calls and unplugged headphones when another device plays on your phone.
* Fixed a button pressed during a dropout getting lost without a word. Play, pause, volume and seek are sent when the connection is back, and anything else says it got no answer.
* Fixed headphones changing over, or a busy sound card, ending the stream at once. It tries for five seconds first.
* Fixed Next, Back and a change of output acting on the old song while a new one was still opening.
* Fixed songs you keep offline stuttering at every song change while their server is away.
* Fixed Shuffle leaving out songs when you started a list from the middle. The one you picked goes first and all the others follow.
* Fixed an endless mix adding songs without end with Repeat One on.
* Fixed the sleep timer's end of song with crossfade on, where it never stopped.
* Fixed podcasts: an episode that breaks off keeps its place instead of counting as played, and a finished one you play again resumes where you left it.
* Fixed radio staying on the old output after you picked another one.
* Fixed playing on another device with a fixed output rate set, such as 96 kHz.
* Fixed the last fifth of a second of an album being cut off, and no sound after PipeWire restarts.
* Fixed one damaged sample in a file silencing the EQ or the amp stack until the next seek.
* Fixed a USB DAC picked for bit-perfect on Android getting lost each time you plugged it in again.
* Fixed Chromecasts and DLNA renderers that were switched off still showing as playing, and Snapcast ending after a short dropout.
* Fixed hearts given offline, or before linking Last.fm, disappearing when the song played. Last.fm can't take a heart out of your library any more.
* Fixed scrobbles and listens made offline being thrown away over a wrong key or address in Settings.
* Fixed lyrics with an offset moving the wrong way, and lines like [Chorus] showing blank.
* Fixed a server that suddenly lists nothing emptying your library here, one bad album stopping the whole sync, and a renamed server losing its pins, plays and playlists.
* Fixed adding a song to a server playlist overwriting what another app had put in it, and a dropped connection leaving it half empty.
* Fixed downloads failing on a short network drop, a Wi-Fi login page being saved as a song, and a crash when a server with thousands of kept songs was away.
* Fixed songs on a full disk not playing from a server. They stream.
* Fixed editing a playlist during a scan failing with "database is locked".
* Fixed a folder inside another library folder losing its songs when its drive was unplugged, and deleted songs coming back from a drive's hidden trash.
* Fixed undoing a playlist removal from another page, which could lose the songs for good.
* Fixed the window freezing when a network folder stops answering.
* Fixed passwords that couldn't be saved when the keyring is there but doesn't work. They go in the app's own file.
* Fixed iPod syncs that filled the iPod so full that none of it showed up. It stops while there's room for the song list.
* Changed the cover cache on disk to stop at 2 GB, 512 MB on Android. It grew forever.
* Changed Stop to let go of the sound card after 30 seconds, as a pause does.

Why: Remote control dropped whenever the sound came along. The player gave up on the other device after six seconds while that one kept trying for twelve, so one stall in the Wi-Fi ended it. Everything else came out of going through the rest of the player with the same suspicion.

## 2026.12.26 - v5.1.0 - Play on another device, a TV app and a Docker version - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v5.1.0)

* BREAKING: Control a device, which was called remote control, needs v5.1.0 on both devices. An older one can't control this one or be controlled by it.
* Added Play on a device: your music comes out of another device's speakers, and this one stays in charge of it. It works with PatinaPlayer on another computer or phone, the new TV app and the new Docker version. Pick it under Play on, and type the code the other one shows. It's remembered after that.
* Added Let others play here, in Settings under Remote control, for the device with the speakers. It's off until you turn it on, and it doesn't let anybody control the player.
* Added a remote button: under the volume bar in Library and the Mini Player, in Classic's bottom bar, and as Other devices in the lists of places. It has Control a device, Play on a device and Let others play here, so you can choose where the sound goes from Now Playing.
* Added This device's own sound, behind the remote button while you control another player. It picks the output, or the device to play on, for the music of the device in your hands. All of that used to go to the other one.
* Added an app for Android TV and Google TV, as an APK of its own for 32-bit and 64-bit boxes. It shows the cover and the song on the whole screen, and the TV's remote can pause and skip. Its PIN is in big numbers on the screen, and you can change it with the arrow keys.
* Added a Docker image, `ghcr.io/nullangst/patinaplayer`, for a server with speakers plugged into it. `CONTROL_PLAY` in the compose file makes it something to play on, a whole player to control, or both. The steps are in https://github.com/NullAngst/PatinaPlayer/blob/main/docker/README.md
* Added Now Playing, Up next and Lyrics to the Record Wall's list of places. Now Playing opens the Mini Player.
* Changed the icon, everywhere: it's a copper cassette behind green waves now.
* Changed the name of remote control to Control a device, to tell it from Play on a device. It works as it did.
* Changed what a long pause does: after 30 seconds the sound card is let go, so other programs can have it and a laptop uses less power.
* Changed how PatinaPlayer works through big libraries: moving folders, downloading a lot at once and counting plays are faster, and controlling another player uses less data.
* Fixed the Library tab in the Library layout, which stayed on Settings after you'd been there. It goes back to your library from any page now.
* Fixed the Record Wall's seek bar jumping back to the old place for a moment after you moved it.
* Fixed Cover backdrop set to Everywhere, which did nothing on the Record Wall.
* Fixed the row of buttons under the volume bar running out of its place in a narrow window.
* Fixed messages about this device not showing while you control another one, such as the device you play on going away.
* Fixed long names in windows and lists pushing other things out of view, and lists too low for a finger on a touch screen.
* Fixed text and handles that were too faint over the cover backdrop, and error messages in Kawaii Light.

Why: The computer with the music and the speakers you want to hear it on are often in different rooms. Remote control could only play what the other device has, so a TV or a server with nothing on it had no part in this. Now anything with speakers can be a place to play.

## 2026.12.25 - v5.0.0 - Three layouts, with a new one from the start - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v5.0.0)

* BREAKING: Remote control needs v5.0.0 on both devices. An older one can't control this one or be controlled by it.
* Added three layouts to pick from in Settings, Appearance. It changes right away, on the desktop and on Android. The terminal app stays as it is.
* Added Library: the song playing has the left side, with its cover, waveform and buttons, and your music is beside it. Up next and the lyrics are tabs over it. The colors come from the cover.
* Added Record Wall: covers edge to edge, with the player floating over them and big buttons. An album opens on the wall in the color of its cover. It's meant for a tablet on a stand or a wall, and works on anything else.
* Added one place for where your music comes from: the All sources button in Library, and in the Record Wall's list of places. Pick what to show, see how each server is doing, sync it or edit it, and add a folder, a server, a station or a podcast under Add music.
* Added an Add music button to the empty library, in Library and Record Wall.
* Changed what the app opens in, for everyone: it's Library now. To go back to how it was, open Settings, Appearance and set Layout to Classic. Classic is the 4.9.0 window as it was, and your settings for it are kept.
* Changed remote control to keep the layout of the device you hold. A tablet on the wall stays a Record Wall while it runs the computer. The theme is still the other player's.
* Fixed the arrow keys moving to a cover outside the window without scrolling to it.

Why: The old window had a sidebar, a bar at the bottom and a page of its own for the song playing, and all of them wanted room. The Mini Player showed how much nicer it is when the music gets it. Library builds on that, Record Wall is for a screen you look at from across the room, and Classic is there for whoever liked it the way it was.

## 2026.12.25 - v4.9.0 - Android windows keep the top of the app in view - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v4.9.0)

* Fixed the top of the app hiding under the window's bar on Android, in desktop mode or any other window. The app starts right under the bar now, and moves back up when it fills the screen again.

Why: The app measured the bars of the whole screen, and a window's own bar, the one with the close button, isn't one of those.

## 2026.12.25 - README rewritten for people who just want a music player

* Changed the README to start with what PatinaPlayer is good at, with screenshots. It gets more technical the further down you read.
* Changed where building and releasing are explained: that's in Releases_Readme.md now, with how the code is laid out.

Why: The README opened with file formats and server APIs, and the reasons to use the player were buried under them.

## 2026.12.25 - v4.8.0 - Tag editor, plays that follow moved files, listening by month, a Flatpak - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v4.8.0)

* Added Edit tags, in the menu of a song or an album (`T` in the terminal app). A song has all its fields, an album the ones its songs share, and a field you don't touch stays as it is in every file. Each file is written to a copy, read back and only then replaced, so nothing half-written is left behind. On Android the menu shows only while you control another player.
* Added By month under Listening: every month and year you listened in, with the time and how it compares with the one before, the plays, how many songs were new to you, the busiest day, and the top songs, albums and artists. Play it, or add it to a playlist, like any view.
* Added Folders to leave out, in Settings, Library, and Leave out of the library in a folder's menu. It takes a name, a pattern like `*demo*`, or one folder's path. The files stay where they are, and the plays and ratings come back if you let the folder in again.
* Added a Flatpak, with a repository to add as a remote, so `flatpak update` brings new versions. It has both apps. iPod sync isn't in it, since Flatpak's runtime has no libgpod.
* Changed what happens to a file you move or rename, in the app or outside it: its play count, rating, playlist entries, history and the date it was added go with it. It used to count as a new song.
* Changed search to ignore accents, so `bjork` finds Björk, and to put titles first. A song that only matches by its album comes after the ones with the word in their title.
* Changed artists and folders without a picture to show the cover of the album you've played the most there. Those grids were mostly blank.
* Changed the window to draw again only when something you can see has moved. It drew about 20 times a second while a song played. The visualizer's timer runs only while a visualizer shows. Both are easier on a battery.
* Changed long queues to take less work when you play, shuffle or browse, and a rating in a long list to change that row instead of reading the whole list again.
* Changed the first scan to show songs as it reads them, and to keep them if you close the app halfway. It used to start over.
* Changed covers in memory to stop at 128 MB. The ones not seen for the longest go first.
* Changed the badges in the bottom bar to make way sooner, so the song's title has room beside the cover.
* Fixed a drive that isn't mounted taking all of its songs out of the library, with their play counts, when its mount point was left behind as an empty folder. They're kept, with a note saying why. The same goes for a folder that can't be read.
* Fixed a damaged spot in a file ending the song there. It's skipped, and the song goes on.
* Fixed a song still playing after you took it out of the queue near the end of the one before it. Songs added, moved or shuffled at that point play in the right order too.
* Fixed taking a paused song out of the queue starting the next one.
* Fixed a queue with nothing left that can play staying on "Playing" forever.
* Fixed a folder whose name isn't valid text opening empty.
* Fixed Forward after a click on a breadcrumb skipping the levels in between.
* Fixed a new rating not showing in views opened before it.
* Fixed album pages getting empty Artist and Plays headings once a song played.
* Fixed the headings of long lists and playlists sitting a little to the side of their columns, and a view's title being cut to a letter or two beside an open panel.
* Fixed notes covering the buttons for picked songs.
* Fixed Artists and Genres saying "1 album" for all of them together when each had one. It says "1 album each".
* Fixed the source button being off center in the folded sidebar, the main button's lower edge being cut off in the Kawaii themes, and the headings of the Queue, Lyrics and Info panels sitting higher than what's beside them.

Why: A review of the whole player found places where it lost what it knew about your music, stopped a song early or worked for nothing. The new features build on the same idea: your plays and ratings should outlast a tidied up folder, and be worth looking back at.

## 2026.12.23 - v4.7.0 - Android widget that fits the size you make it, no more blink when seeking - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v4.7.0)

* Added layouts to the Android widget for the size it's made. Wider than tall it's still the strip. Taller than wide it's one column with the cover as big as fits, and bigger text and buttons when it's big. Before, the cover stayed small in the middle of an empty box.
* Added the next four songs to a widget that's taller than the cover can fill. Tap one to play it.
* Added a narrower size to the widget: it goes down to about two cells wide.
* Changed the widget's cover to a sharper picture, since it can be much bigger now.
* Fixed the widget's buttons being cut off when it was made narrow. The cover kept the size it had before. Now it always gives way to the buttons.
* Fixed the widget's text being cut off at one row with a big system font.
* Fixed Now Playing blinking to "Nothing playing" for a moment when you seek or go to another song. The bottom bar, the Mini Player, the Android notification and widget, and a player controlling this one got the same blink, and don't any more. A song from your library or a server shows right away when you go to it, while it still loads.
* Fixed the widget being white with hardly readable text in Android's widget picker. It's in the Runout theme there.

Why: The widget had one layout for one row and one for everything else, so big was mostly empty and narrow lost its Next button. A widget should fit whatever size you give it.

## 2026.12.23 - v4.6.0 - Mini Player, waveform seek bar, new Android widget - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v4.6.0)

* BREAKING: Removed Starting volume from Settings on Android, since the phone's own volume is the volume. Use that one.
* Added the Mini Player, from a button on Now Playing or with Ctrl+M: the sidebar and the bottom bar go, and the cover, the song, its stars, the transport and the volume get the whole window, with Back To, Up Next and Lyrics in tabs. On a wide window it's two halves, on a narrow one a column, and it goes down to a strip of 260 by 104 with the cover, the song and its buttons. It has your theme, backdrop and cover accent, and Exit Mini Player goes back to Now Playing.
* Added a switch to it by itself for a window under 600 wide while Now Playing is open, and back once it's wide again.
* Added a waveform to the Mini Player's seek bar. It's worked out for the song playing and the next three, and kept, so a song is only done once. Until it's there, and for radio, it's the plain bar. Songs on a server get theirs once they're downloaded.
* Added Settings, Desktop, In the app menu, for the AppImage: a menu entry with its icon, for the AppImage you last started. On Wayland it also gives the window its own icon instead of the yellow W. Off, the default, there's none, and turning it off removes it.
* Changed Now Playing to a page like the others in the sidebar. It has no X any more: go somewhere else, or Back, and you're where you were.
* Changed Now Playing on a phone to the Mini Player's one column, with bigger buttons. Swiping the cover for the next song and swiping down to close are still there.
* Changed the Android widget to look like the Mini Player's strip, two rows tall: the cover, the song, the buttons under it, and a line for how far the song is. Made shorter, the buttons go beside the title. One already on your home screen stays the size it is: long press it to stretch it.
* Fixed the volume of a phone that's controlled from another player. The slider there changed a volume of the app's own that nothing showed, under the phone's media volume, so it got quieter with neither the phone's slider nor its volume moving. It's the phone's media volume now, and the slider on the controlling device follows the phone's volume buttons.
* Fixed starting the app on Android turning the phone's media volume down, to 80% of what it was, or whatever Starting volume said.
* Fixed the desktop window's buttons being cut off when it's small on Now Playing.
* Fixed a radio station showing its name twice on Now Playing, and not the song it says it's playing.
* Fixed `/` and Ctrl+F in the desktop app's Settings searching for songs. They find a setting there, as the box says.
* Fixed the menu on a row whose title is cut off not showing the whole title at its top.
* Fixed the columns of a song with stars sitting a little to the right of the others'.

Why: The window was made for a big screen, and shrunk down it was big buttons that ran off the edge. Plexamp's small player does it better, so this one works that way too, in this app's looks.

## 2026.12.23 - v4.5.0 - Remote control: security fixes, who's connected, faster lists - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v4.5.0)

* BREAKING: Remote control needs v4.5.0 on both devices. An older one can't control this one or be controlled by it.
* SECURITY: Fixed a way for someone with the remote control code to read pictures from any folder, and to save or delete artist and album pictures in any folder. They're only read and saved for music on a server, in a library folder or in the queue now.
* SECURITY: Fixed New code being handed to the very device it shuts out, if that one had asked something just before.
* SECURITY: Fixed `config.toml` staying readable by others on the same computer when its remote control code was made by an older version. It's closed to them when the app starts, not at the next change to a setting.
* SECURITY: Fixed one device on the network being able to keep all others from connecting, by opening connections and saying nothing. One address gets eight of those.
* Added the devices controlling this player to Settings, Remote control, each with a Disconnect button, and a note when one starts to. Disconnect ends that one's remote control and leaves the others alone.
* Changed what a controller is sent after each song: the one row whose play count went up, not the whole list again.
* Changed the remote control and cast servers to sleep until someone connects. They looked 20 times a second, and each new connection waited for the next look, so starting to control a player is quicker too.
* Fixed a song whose file name isn't valid text (from an old Windows disc, say) stopping a library scan for good. It's in the library and plays now.
* Fixed a broken address in a radio playlist (one with a NUL character in it) being able to stop the player.
* Fixed moving a radio station from a controller taking another station along, if the list had changed on the other device meanwhile.
* Fixed another program opening a song through MPRIS while another player's sound comes out here. The path went to that player, which doesn't have the file. The program is told why now.
* Changed this file from changes.md to CHANGELOG.md, in the Better Changelogs format. Every entry is still here.

Why: A review of the whole-app remote control before its first release, and of what it touches.

## 2026.12.23 - Remote control: players remembered, one to start with, and five at once

* Added a memory to Control another player: every player you've controlled, the last one first, each with its code. The small x beside one takes it off the list (`x` in the terminal app). The one remembered before is on it. If a player has another address now, it's found again by its name.
* Added Control player on startup, under that: pick a remembered player, and the app goes straight into controlling it when it starts, with "Starting remote control" on screen until it answers. It tries for 12 seconds, as long as remote control waits for a player that's out of touch, then stays on this device; a tap, a click or a key does so at once. Not when it's started with files to play. None by default.
* Added room for up to five devices to control a player at once. A sixth is told there's none. There was room for two or three before their connections ran out. Each hears what the others do, and what one asked for (a search for DLNA servers, a page to sign in on) goes to that one only.
* Changed the name of Settings, Other devices to Remote control, since that's what is in it.
* Changed Stream to the controlling device to play on the first one that connected, not on whichever came when nothing else was playing there. Every connected device is in Play on, and two with the same name are numbered.
* Fixed devices staying on the Play on list after they were gone. One that stops controlling is off it at once, one whose app was closed or crashed within about a second, and one that lost the network after 6 seconds instead of 12. One that was only out of touch is back on it by itself; it used to be missing until it connected again.

Why: Requests to have one device always control another, and several control the same one.

## 2026.12.23 - Remote control: the other player's theme, and bug fixes

* Added the other player's looks: while controlling it, the window has all of that player's Appearance settings, which are theme, sidebar, cover backdrop and accent, Minimal UX and visualizer (the terminal, its theme). Changing them, on either device, shows on both right away, and so do the sidebar's own fold buttons and a click on the cover for the next visualizer. An Android phone's Material You colors come along too. On exit this device's own are back; nothing about them is changed or saved. The Drive screen comes up only while controlling an Android device, if it's on there.
* Added Pause when controlling another player, at the bottom of Settings, Other devices: this device's own music waits while you control another player, and goes on when you exit (`pause_when_controlling` under `[remote]`). Off by default, so it keeps playing, as before.
* Fixed the headings in the sidebar (Listening, Sources, Play on) during remote control: they fold and open right away. They only did once something else changed. The button that folds the sidebar to icons shows every group again there too.
* Fixed the bottom bar going to two rows where one fits. With Minimal UX off it did so at some widths and went back to one at narrower ones, and a long output name was enough to set it off, so picking another output or controlling another player could too. The output's name is cut short first, then the format and the name go, then the status badges; two rows are for narrow windows only. The volume is no longer cut off at the edge at some of those widths.
* Fixed long waits when the other player stops answering just as something is pressed. The window waits for three seconds at the most. It could be five or more, and at five Android offers to close the app.
* Fixed times far past anything real, from a broken player at the other end, stopping the app: a song's length, its position or a podcast's speed.

Why: Requests to see the controlled player as it looks itself and to pause for it, bugs seen on a tablet and the desktop, and a last look for crashes.

## 2026.12.23 - Remote control: held to what it's for

* SECURITY: Fixed someone with the code being able to have a playlist or a library backup written over any file of yours, and a backup deletes what's there first. What's written for a controller has to be a playlist (`.m3u8`, `.smart.toml`) or a backup (`.db`) by its name, and a backup never replaces anything.
* SECURITY: Fixed commands with an odd number in them (a skip of a billion years, a knob the amp hasn't got, a sleep timer past the end of the calendar) stopping the player being controlled. It took the code to send one. They're refused now, or taken as far as they go.
* SECURITY: Fixed guessing the code being quicker from a whole network of addresses. Everyone together gets a hundred tries a minute, besides ten from each address. A device that had the right code lately still gets in meanwhile.
* SECURITY: Fixed `config.toml` being readable by others with an account on the same computer, unless your home folder kept them out. Only you can read it once there's a remote control code in it.
* SECURITY: Fixed the controller taking everything from the player it controls. A sign-in page has to be a web page to be opened, names are cut to one short line, and it doesn't keep more than a set amount of text.
* Changed how long a connection that hasn't shown it has the code stays open with nothing said: 10 seconds, not 20.

Why: An audit of the remote control.

## 2026.12.23 - Two volumes in remote control, and bug fixes

* Added a second volume while controlling another player, so there's one for each device. On a touch screen the volume popup has a second tall slider on the left, and small orange text under each says "local" or "remote". On the desktop the bottom bar has a second slider under the first. In both, the loudspeaker is this device's and the orange remote control is the controlled player's. Each has its own mute. On a phone, local is the phone's media volume, as ever.
* Changed the local volume and mute to count for the other player's sound too, while it plays on this device. Before, only that player's own volume did.
* Fixed the end of three menus on Android being out of reach under the system's navigation bar or taskbar: the sleep timer's, a podcast's speed, and a favorite's low in the sidebar. They end above it now.
* Fixed the look of an open group in Settings: its heading stays lit, and its panel starts behind the heading. The panel used to begin under it, with its square corners showing.
* Fixed the buttons beside a page's title (Open all and Fold all in Settings, Play and Shuffle in a folder) sitting right on the list under them.

Why: A request to set both volumes from the controlling device, and bugs seen on a tablet.

## 2026.12.23 - A name for each player in remote control

* Added Player name, in Settings, Other devices, between Remote control and its code. It's what a player is called on the other device: "Browsing on Living room", "Changing settings for Living room", its place in Play on, and the list of players to control. It counts both ways round, whether the player is controlled or controls another (`name` under `[remote]`). A new name shows at the other end right away.
* Changed what a player with no name goes by to the device's own name: the one in Android's settings (or the model), the device name in a Linux desktop's settings, or else the hostname. Phones were all called "Android phone", and computers without /proc, like those with FreeBSD, "PatinaPlayer".
* Changed the list of players to control to say the name first and then the address: "Living room - 192.168.1.5:7373". The player controlled last is remembered by its name too. It only had its address.
* Fixed two devices with the same name not seeing each other in that list. A player left out any that was called the same as itself.

Why: A request to tell players apart by a name of your own.

## 2026.12.22 - Playing on the device that controls this one

* Added a new entry to Play on while a player is being remotely controlled: the device that's controlling it. On the controller it says This device. The controlled player still does everything, with its EQ, amp, leveling and volume, and the sound comes out where you are, about a third of a second behind. The entry isn't there when nobody is controlling the player.
* Added Stream to the controlling device, at the bottom of Settings, Other devices, which does that by itself whenever another player starts controlling this one. Off unless you turn it on (`stream_to_controller` under `[remote]`).
* Added a way back for the sound: when the controller exits or can't be reached any more, it goes back to the controlled player. It plays on there if it was playing there before, and pauses if it wasn't.
* Added a pause for the controller's own music while the other player's comes out of the same speakers. It goes on after. Meanwhile the media keys, the tray and Android's lock screen show and control the player you hear, which also keeps it playing on a phone with its screen off.
* Added the sound to the encrypted remote control connection, as 48 kHz 16-bit stereo, about 1.5 Mbit/s. The controller asks for more as its sound card plays it, so the two don't drift apart, and a slow network makes the music wait instead of skipping ahead. After a gap it keeps more in hand, up to two seconds.
* Fixed a radio station that's playing staying where it was when you pick another device in Play on, until you started it again. It moves now. A paused one stops, since what it was saying is over.
* Fixed the terminal app's status bar naming the device it's playing on twice. Once leaves room for the song.

Why: A request to hear a remotely controlled player on the device you control it from.

## 2026.12.22 - Remote control: clearer about which device it's on, and bug fixes

* Added a moment's clear window when going over to another player and coming back, which says so: "Starting remote control" or "Exiting remote control", and the device's name. The page fades into the app after about a second in all, and takes the clicks until then, so a second one on Exit remote control doesn't land on something else. The terminal app does the same.
* Added a line in orange over every page's title while controlling another player, with what it does and on which device: "Browsing on", "Searching on", "Changing settings for", "Changing the EQ on", "The queue on". Now Playing, the Drive screen, the search box, and the bar when nothing's playing have one too.
* Added a check against loops: a player that's in remote control mode can't be remotely controlled itself. Trying says "it's in remote control mode itself. Exit that there first." If a player that's being controlled goes into remote control mode, whoever controlled it goes back to their own app and is told why. So two players never control each other, nor three in a ring, and a player given its own address says that's itself.
* Changed the terminal app to keep PatinaPlayer over the sidebar at all times, not only during remote control. Ctrl+X, the way out, shows over every page during remote control, on a narrow terminal too, where only the bar used to say it.
* Fixed this device's own colors not coming back after remote control with nothing playing here. The other player's blurred cover and cover accent stayed, since the backdrop was only made again for a song. The same went for controlling a player with nothing playing while this one had a song.

Why: Bug reports and requests from trying the remote control.

## 2026.12.22 - Fixed the end of the queue, and seeking

* Fixed seeking in the last couple of seconds of a song going to the next one. By then the decoder is into that one, and the seek went there instead. Back near the end did the same.
* Fixed the last bit of the last song not always playing. If it reached the output at just the wrong moment, up to a few hundredths of a second were thrown away as already played. Most likely with bit-perfect output.
* Fixed skipping back or forth several times quickly not adding up. A skip pressed before the one before it had landed counted from 0:00, or from where an earlier one had got to.
* Fixed the position showing 0:00 for a moment after a seek, a changed output setting, or the output going away (a Bluetooth headset switching off).

Why: Two tests that failed now and then, found while checking the remote control, and what turned up while looking into them.

## 2026.12.22 - Remote control of the whole app

* BREAKING: Remote control needs this version on both players. An older one can't control it any more, not even the song and the volume, since it would send the code in the open. Update both.
* SECURITY: Fixed the code going along with every request, for anyone on the network to read. Everything between the two players is encrypted now, with a key they work out from the code each time they connect (SPAKE2, then ChaCha20-Poly1305), and the code itself is never sent. A recorded command can't be sent again, and each connection allows one guess at the code.
* Added the whole app to remote control. Control another player (Settings, Other devices) puts that player's app in place of this one's window: its library, folders, search, playlists, radio, podcasts, servers, downloads, queue, EQ, amp and settings, all working as they do on the device itself. The small Now Playing panel it used to open is gone.
* Added control from anywhere to anywhere: the controlled player does all of the work, and the controller draws it with its own theme, window size and layout, so the window, the terminal app and Android can each control any of the others.
* Added a small orange "remote" under PatinaPlayer in the sidebar while it lasts, and Exit remote control, outlined in orange, at the very bottom. It brings back this device's own player where it was left. That one keeps playing meanwhile, and keeps the media keys and the tray.
* Added remote control to the terminal app (Ctrl+R, or from Settings; Ctrl+X exits).
* Added covers and the visualizer from the controlled player. Saved server passwords and tokens never leave it.
* Added a question before turning remote control off from a controller, since it ends there.
* Changed how often a controller asks what's new: right after you do something, then less and less often, down to once a second as the old panel did. With nothing being asked, being controlled costs a player nothing: it's woken for each question rather than looking out for them. The server, port, code, discovery and commands are the same as before, with more of them, inside the encryption.
* Changed the terminal app's sidebar to scroll when it's longer than the screen.
* Fixed the cover at the top of an album's page staying blank until something else on the page changed. It shows as soon as it has loaded.

Why: Requests to control the entire app from another device, not only what's playing, and to encrypt the link with the pairing code.

## 2026.12.10 - v4.4.0 - Security patches, backend overhaul - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/v4.4.0)

* SECURITY: Fixed anyone on the network being able to hold connections open forever, or send endless headers. Remote control and the cast stream share one small HTTP server with limits: a request has 10 seconds to arrive and 16 KB of headers, and at most 16 connections are open.
* SECURITY: Fixed other apps on an Android phone being able to browse the library through the media service. Only Android Auto, the Assistant, the system and the app itself can.
* SECURITY: Fixed request errors showing their URL, which can carry a login or the Last.fm session key.
* Fixed the version the apps report. It comes from the release tag now: `--version`, the User-Agent on every request, Plex, ListenBrainz and Snapcast all said 0.1.0 before. Tags with a capital V work, and the release's smoke test checks the version.
* Fixed a power cut while the config was being saved leaving it cut short, so the app wouldn't start. config.toml, presets, playlists, smart playlist files, covers and the secrets file are written whole and flushed to disk before they replace the old file.
* Added a crash report. What happened, with a backtrace, goes to `crash.txt`, and the next start says where it is. Before, a panic on one of the app's threads went to a stderr nobody sees.
* Fixed a panic taking the window down with it the next time anything touches the queue.
* Changed wrong remote control codes to lock out the address that sent them, not everyone.
* Changed new remote control codes to eight digits.
* Changed salts, the remote control code and the device ids to come from the system's secure random source.
* Removed ring. Plex's key uses aws-lc-rs, which HTTPS already builds.
* Added an extra trusted certificate to Settings, Connections, for servers with a certificate from your own CA, and on Android, the certificates installed on the phone. Both reach FFmpeg's streams too.
* Fixed a crash when PipeWire fails to start. It always hands back to ALSA.
* Changed how the renderer is shared with PipeWire's realtime thread to a way the compiler checks.
* Changed answers from the internet (feeds, covers, lyrics, Last.fm, ListenBrainz, plex.tv) to be capped in size.
* Changed the packaging scripts to pass shellcheck with no warnings, use printf, and pick the newest SDK pieces without parsing `ls`. AppRun uses the AppImage's own APPDIR.
* Added the `Cargo.lock` each release was built with to the release.
* Changed big files to be split by feature: the window's bridge (7,425 lines) into 37 files, the Slint UI (7,743 lines) into 18 with the sidebar, the bottom bar, the dialogs and the touch sheet taken out of the window, the browser into 16 more, Settings' rows by group, the config, the cache worker, smart playlists, and the terminal app's drawing and keys.
* Removed the owner's name from tests and fixtures.
* Changed LRCLIB's User-Agent to point at the real project page.

Why: A code review of the whole repository.

## 2026.11.23 - V4.3.0 - Fixed fast scrolling on touch screens - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V4.3.0)

* BREAKING: Removed pull to refresh. Refresh is a button in Artists, Albums, Songs, Genres, Folders and Playlists now (in the "…" menu on a phone), doing what the pull did. Podcasts keeps its own Refresh.
* Fixed quick flicks not scrolling the list. Slint's swipe handler, which pull to refresh was built on, holds each touch back while it decides whether it's a swipe, so a fast flick never reached the list, and several fast flicks in a row could start a pull and sync every server.
* Fixed rows and queue rows lighting up as hovered on a touch screen. A touched row kept the hover after the finger lifted, so a fast scroll left several rows lit at once.

Why: Bug report with two screen recordings: fast scrolling stuttered, rows stayed highlighted, and syncs started on their own.

## 2026.11.23 - V4.2.0 - Fixed pull to refresh taking over a scroll - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V4.2.0)

* Fixed scrolling up a list and reaching the top turning into a pull to refresh partway through the same touch, which stopped the list from scrolling until the finger let go. Whether a touch can pull is decided when the finger goes down: only one that starts with the list already at the top. A pull, once started, still holds the touch until it's let go: Slint's swipe handling can't hand a gesture back to the list.

Why: Bug report: a scroll up the list got grabbed by the refresh gesture at the top and wouldn't scroll again without letting go.

## 2026.11.23 - Fixed the FreeBSD build, CI and release workflows

* Fixed the FreeBSD build. FFmpeg's configure looked for gcc, which FreeBSD doesn't have. build-ffmpeg.sh takes CC now, and build-freebsd.sh sets it to cc (clang).
* Changed the FreeBSD job's setup and build steps to stop at the first command that fails and print each command first, so the log shows which. A failed package install used to go unnoticed until the next step, which only said "ssh exited with code 1". rustup's installer is downloaded to a file before it runs, pkg updates its catalog first, and the setup prints the FreeBSD version, free disk and memory. The VM gets 12 GB of memory, and cargo builds two crates at a time, for the link with LTO.
* Removed `usesh`, which vmactions no longer has.
* Fixed what Rust 1.100's clippy flags in CI: `chunks_exact` with a constant size (use `as_chunks`) and two index loops, in the amp's oversampler, the channel tools, the limiter, the EQ and the tests.
* Fixed the Servers workflow. The newest Gonic image won't start without its playlists, podcasts and cache folders; they're mounted now. Ampache's image installs itself from environment variables (its database and the admin account) instead of the command-line installer, which now wants a config file before it runs; the catalog is added and scanned once it's up.
* Changed every GitHub action to its newest major, all on Node 24: checkout v7, cache v6, upload-artifact v7, download-artifact v8, setup-java v6. That ends the Node 20 deprecation warnings.
* Changed the three builds to live in build.yml, a reusable workflow. Release runs it on a tag and attaches the files, as before, and still ships whatever built if one of the three fails.
* Added Test build, a workflow that runs the same builds on any branch with no release, so a change can be built and checked before a release and tag are made.

Why: The first FreeBSD release run failed, CI and Servers had been failing on main, every run warned about Node 20, and a broken build meant deleting and remaking the release to try again.

## 2026.11.23 - V4.1.0 - UX overhaul, bug fixes, FreeBSD build - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V4.1.0)

* Added a letter scrubber down the right edge of long A to Z lists, on every platform: press or drag for a letter, the list jumps there, the letter shows big beside the finger. It works out from the rows which column the list is sorted by, and stays away from lists in other orders.
* Changed going back to a view to land where it was scrolled to. A view opened from the sidebar still starts at the top.
* Added pull to refresh: pull down at the top of a library view, Playlists or a server page (touch) to sync the server picked in the sidebar (or all of them) and check the local folders. Podcasts fetches the feeds.
* Added recent searches: the last eight, under the empty search box on the desktop and inside Android's search box. A tap searches again; Clear empties them.
* Changed synced lyrics to keep the playing line in the middle of the panel, larger, the rest dimmed, sliding from line to line. On by default; Settings, Lyrics, "Keep the playing line in the middle" turns it off.
* Fixed plain lyrics showing LRC header tags ([ti:...], [ar:...], [by:...]) as lines.
* Changed lists to drop a column that every row leaves empty or has the same thing in (a folder of folders has no Artist or Time column, one artist's playlist no Artist column); a shared artist or album goes under the view's title. The title gets the room.
* Changed empty pages to say what fills them: Hearted songs points at the heart, playlists and Downloads say what to long-press (or right-click).
* Added an arrow to a row of buttons that scrolls sideways, at the edge with more past it, which scrolls it.
* Changed a view's buttons on a phone to the first two (Play and Shuffle, mostly) and a "…" menu with the rest, so nothing is cut off.
* Removed the sleep timer and the volume from the bar at the bottom on a phone (both are on Now Playing), so the song's title has about twice the room.
* Changed the volume on Android to be the phone's media volume: the volume buttons and the slider are one volume, and the slider follows the buttons. The app's own volume goes into the phone's once, so nothing gets louder, and stays at 100%. Casting and bit-perfect keep the app's own.
* Added haptics on Android: a buzz on a long press, on picking rows and on each scrubber letter, following the system's touch feedback setting.
* Fixed the heart on Hearted songs and the gear on smart playlists showing as empty boxes on Android. They're drawn now; JetBrains Mono has neither and Android has no fallback font. The same for the caret on choice buttons (missing from Inter), and two kawaii-theme marks no bundled font had.
* Fixed the song stopping and going back to its start when the sound moves to another device on its own (a Bluetooth headset connecting or going away, an ALSA device going missing). It pauses where it was, on a fresh output for the new device.
* Fixed the visualizer jumping with a big buffer_ms. Each frame reads the samples being heard at that moment, worked out from when the renderer's blocks came, instead of the newest ones, which changed only once a block. It runs at about 60 frames a second, and the bars fall at the same speed at any frame rate.
* Fixed Settings rows losing their highlight with the pointer over their text. The text's own touch area used to take the hover from the row.
* Added Display server to Settings, Desktop: Automatic (Wayland when there is one) or X11 (XWayland), from the next start.
* Added a FreeBSD build: a tarball made in a FreeBSD VM on every release (packaging/build-freebsd.sh). pipewire-sys gets patched for FreeBSD's renamed pw_init (pipewire_init) during that build only, the way the Slint Android patch works: fetched at Cargo.lock's version, checked, patched, handed to cargo with --config. Linux builds are untouched. build-ffmpeg.sh takes MAKE=gmake for it.

Why: UI and UX ideas picked from a review of the phone app; bug reports (missing icons on Android, the volume buttons and the slider being two volumes, a Bluetooth switch restarting the song, a choppy visualizer with PipeWire and a big buffer, settings rows losing their hover); a request to force X11; and a friend building on FreeBSD with a hand-patched pipewire crate.

## 2026.11.23 - V4.0.1 - Fixed the Android gap at the top, see-through lyrics, selection bar band, Undo note - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V4.0.1)

* Fixed the gap under the status bar (or over the navigation bar) on Android. The bars' sizes from Android were turned into the window's units once and kept, and they can arrive before the window has its real scale, which made them two to three times too tall. They're worked out again whenever the scale changes.
* Fixed Lyrics, Info and the Queue on a phone or a narrow window letting the list under them show through. With the cover backdrop on, the panel let both the backdrop and the list's rows through, so the lyrics sat on top of song titles. On a phone the panel is now solid, with the backdrop drawn into it lined up with the rest of the screen, so it still matches. Beside the list on a wide window it's as it was.
* Fixed the selection bar sitting on an empty band. It floats over the list again. The list used to stop two rows above the bottom while the bar was up, which left a strip of plain ground around the bar and cut the rows off at a hard line when scrolling. The list (and the queue) now runs to the bottom under the bar, and only its last row carries the extra room, so the last song still scrolls clear of the bar to be tapped.
* Fixed the Undo button taking its note's whole width and sitting 10px out past its left edge, covering the note's text. It's its own size now, at the right.
* Changed the Undo note to go away when you leave the screen it was about (Ctrl+Z still works until the offer runs out), and at once when you tap it.

Why: From a video of the Android app: a gap at the top of the screen, lyrics unreadable over the list with the cover backdrop on, the selection bar's band covering the list, and the Undo button hanging outside its note and staying over the bottom of the list on every screen.

## 2026.11.23 - V4.0.0 - Same as V3.9.0 - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V4.0.0)

* No changes since V3.9.0.

Why: V3.9.0 was released again under a new number.

## 2026.11.18 - V3.9.0 - Fixed the phone drawer closing on group headings - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.9.0)

* Fixed the drawer on a phone closing when you tap a sidebar group heading (Listening, Sources, Play on) to fold or open the group. A heading now leaves the drawer open. Tapping a page in it still closes it, as before.

Why: Folding a group meant opening the drawer again after every tap.

## 2026.11.18 - V3.8.0 - Fixed sidebar group headings drawn twice - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.8.0)

* Fixed the sidebar's group headings (Listening, Sources, Play on) being drawn twice, once small with an arrow and once in section-sized type over it. Making the headings clickable for folding also turned on the layout that draws a section's label. That layout is now left off for headings.
* Fixed the fold arrows, which were text characters the bundled font doesn't have. They're now drawn chevrons at the right of the heading, as Settings' groups have, pointing down while open.
* Fixed an open heading getting a selected row's outline.

Why: The sidebar's group headings showed overlapping text after folding was added.

## 2026.11.18 - V3.7.0 - UX overhaul, touch sheet, panel tabs, undo, Settings search, folding sidebar, terminal palette - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.7.0)

* Changed a long press on a touch screen to open a sheet from the bottom instead of a desktop menu. The song or album at the top, Play, Play next, Queue and Playlist as big buttons, stars for a song or an album, and the rest of the menu as full rows. Back or a tap outside closes it.
* Changed touch or mouse to be worked out from the last press, not set once at the start. A finger gets the sheet, the taller rows and the tap-to-move grips; a mouse gets the menu. A touchscreen laptop or a phone with a mouse switches as you switch.
* Changed desktop menus to be shorter: Go to album and Go to artist in a Go to submenu, and the two cover (or artist picture) choices in a submenu of their own.
* Changed Lyrics, Info and the Queue to share one panel with tabs across its top, instead of up to three panels side by side squeezing the list. Ctrl+L and `q` bring a panel to the front when it's open behind another tab. The window no longer closes panels on its own when it gets narrow, since there's only one.
* Added copying from Info: tap or click a line to copy its value.
* Added Undo in place of confirm dialogs: deleting a playlist, a smart playlist, a saved mix or a station, clearing the queue, and taking songs out of a playlist or the queue happen at once, with an Undo button on the note for 10 seconds and Ctrl+Z, in the window and the terminal app. Server playlists still ask, since the server deletes them for good.
* Added a search to Settings: the search box finds settings by words in their name, help or group, with matching groups open. `/` does it in the terminal app's Settings.
* Changed Sources and Play on to fold in the sidebar. They start folded once a library folder or a server is set up, and what you fold or open is kept in `sidebar_folded` under `[appearance]`.
* Changed the cover search: on the desktop, the artist, album and year fields sit at the top of the cover picker, filled in from the tags, with a Search button, instead of a Search for button that asked for each one in turn. Android keeps the button, since its text goes through Android's dialogs.
* Added a command palette to the terminal app: `:` opens it, and it finds any command by a few letters and shows its key.
* Changed Snapcast stations in Radio to carry a SNAPCAST badge and say what they are, in the window and the terminal app.
* Added Pick none and Invert to the selection bar, for the list and the queue.
* Added tests: a deleted station, smart playlist and playlist put back by undo, songs taken out of a playlist put back in their order, Invert both ways, Settings search with and without a match, folded sidebar groups saved and read back, and the palette's matching.

Why: Asked to do all the UX changes recommended after the last round: a sheet for touch, menus that follow the input in use, one tabbed side panel, copying from Info, undo instead of confirms, Settings search, folding sidebar groups, inline cover search fields, a terminal palette, a Snapcast badge in Radio, and Pick none and Invert.

## 2026.11.18 - Android and selection bar fixes, Info page, Snapcast listening, artist pictures, terminal cast menu

* Fixed using a mouse on Android: the wheel no longer crashes the app, and right-click opens the menu instead of crashing. The crash on the wheel is in Slint's Android backend, which has `todo!()` for scroll events (Slint 1.18 and 1.19 both). It also took a mouse click as a finger touching down on top of the button press, so a right click was a left press and a right press at once. `packaging/slint-android-mouse.patch` makes the wheel scroll (60 px a notch, as on the desktop), and takes a mouse's clicks only from its button events, with moves while a button is held as drags. `packaging/patch-slint-android.sh` fetches the backend at the version `Cargo.lock` has, checks its checksum, patches it and hands it to cargo with `--config` for the APK build only. Nothing pinned, nothing vendored; it follows `cargo update`.
* Fixed playlist files on Android: Import in Playlists opens the system's file picker (any file, copied in under its own name), and Export (a playlist, a list, the queue, a smart playlist's rules) goes through the system's save dialog, as the library backup does. Before, both asked for a path, which on a phone is inside the app's private folder. The save dialog's file type now comes from the extension, so a provider keeps `Mix.m3u8` as it is.
* Fixed the selection bar covering the last rows: while it's up, the list (and the album grid and the queue) ends two rows short of the bottom, so the last row scrolls out from under it and can be tapped to unpick it.
* Fixed drop-down lists (the smart playlist field list and the rest) closing after a scroll. The popup closed on any release by default, so lifting the finger at the end of a scroll closed it; now only a tap outside does, and a choice.
* Added View info, in the menu of a song, an album (list or grid) and a queue row, and as an Info button on Now Playing (desktop and phone, and in the phone's top menu). It opens a panel where the lyrics go, with everything known: for a song its tags as indexed (every genre, composer, grouping, BPM, comment), rating, heart, plays, last played, date added, the format in full, size, path or server and id, ReplayGain, then every tag in the file as it is now and its pictures, for a local song or a server song in the cache. For an album its artists, years, genres, songs, discs, length, rating, plays, formats, size and folder. From Now Playing it follows the song. Back and Escape close it.
* Changed lyrics to follow the song: with the panel open, the next song's lyrics are looked up as it starts, in the window and the terminal app. Radio gets a line saying it has none. The panel being open is the ask, so nothing is looked up unasked.
* Added a way to take smart playlists to another device: Export rules (menu of a smart playlist, a button inside one, `}` in the terminal app) writes its name and rules to a `.smart.toml` file, and Import in Playlists reads it, beside M3U and PLS. Taken names get a number; rules that don't read are left out and named.
* Added choosing an artist's picture: Find artist picture (Deezer's artist search) and Artist picture from an image file, in an artist's menu in the list and the grid. Saved as `artist.jpg` in the artist's folder where it can be, otherwise in the app's own folder, and it wins over the folder's and the server's.
* Added cover search terms of your own: Search for, in the cover picker, looks again with your own artist, album and year (just the artist for an artist's picture). The year narrows MusicBrainz to that year and puts that year's covers first; iTunes and MusicBrainz answers now carry the year.
* Added Snapcast listening: the Snapcast page lists the snapserver's streams with Listen here, which plays one on this device and keeps it in Radio as a `snapcast://host:1704/<stream>` station. PatinaPlayer connects as a snapclient (Snapcast's binary protocol), puts itself on that stream through the control API, and plays FLAC, Ogg and PCM as they come and Opus wrapped in Ogg pages. Not in step with the rooms. The listener never shows in the room list, and Listen here stops playing to that snapserver first so the sound can't loop. Test station works on them too.
* Changed where the Snapcast page is. It moved from Sources to its own Play on group in the sidebar, since it's where music goes.
* Added a Play on picker to the terminal app, with Ctrl+T (this device, Chromecasts, DLNA renderers and snapservers found, or a snapserver by address), and the status bar shows where it's playing. Before, the Snapcast page was there but nothing could start playing to a device.
* Added tests: a smart playlist file written and read back, a file that isn't one, imports with taken names and bad rules; Info for a song (with the file's tags) and its album; open lyrics following the next song and not opening when closed; the Snapcast listener reading a stand-in snapserver's codec header and chunks as one stream, Opus packet lengths and Ogg checksums, Opus packets from a real file rewrapped in Ogg and decoded, station URLs both ways; the stream list leaving out Patina's own and the silent one, the listener left out of the rooms, and the listener moved to its stream in a group of its own; Deezer's artist answers without the placeholder, a picked artist picture saved in the artist's folder; the years in cover search answers.

Why: The selection bar covered the last row so it couldn't be unpicked; playlist import and M3U8 export on Android went to the app's own folder; a mouse's wheel and right-click crashed the Android app; asked for a View info page from the menu and Now Playing; the smart playlist field list closed when a scroll ended; asked to carry smart playlists between devices; the terminal app had the Snapcast page but no way to cast; Snapcast was under Sources though it's a sink, and asked whether a snapserver could be a source like a radio station; asked for lyrics to follow the song while open, a way to set an artist's picture, and to type the cover search's artist, album and year.

## 2026.11.15 - Fixed Plex 500s on original files, and a server dropping out over one

* Fixed original files not playing when Plex fails on them with HTTP 500. After the one retry, the song is asked for converted (Opus 256 kbps, or the cache's own conversion if one is set) and kept under a .opus name. The fallback from earlier today only went the other way, conversions to originals, and Direct Stream downloads the original.
* Fixed a 500 from Plex taking the whole server offline. Plex's client treated any error status as "can't reach the server", so a 500 during the background library sync marked PoeticPanther offline, without a line in the log. Every song on it then failed at once with "not connected", which is the flood in the log. 500 and 501 now mean Plex answered and failed at the job; 502 to 504 still mean it's not answering. Plex GET calls that fail with a 500 get one retry 1.5 s later, as a dropped connection does.
* Added a line in the log when a server goes offline during a sync.
* Changed songs on a server that isn't connected to stop playback after three in a row, with one message, instead of skipping through the queue (up to 25 at a time, and the log showed about 70 in a few seconds). They aren't marked as broken, since nothing's wrong with them.
* Added tests: an original the server fails on comes down converted; a Plex 500 is retried once and isn't a server gone; a run of songs on a server that's away stops playback with one message. Two cache tests that shared a stand-in server name now have their own.

Why: With Direct Stream, Plex songs failed with HTTP 500 and were skipped, and after a few of them every song on the server failed with "not connected" and the queue emptied.

## 2026.11.15 - V3.6.0 - Plex conversion fixes, smart playlist groups, scrolling lists - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.6.0)

* Fixed Plex conversions that fail with HTTP 500 skipping the song. A download that fails on the server's side before any data arrives is asked for once more a second later, with a new transcode session. If a conversion fails again, the original file is downloaded instead and kept under its real name and extension, so it plays (and plays bit-perfect if that's on). The log names the song and gives Plex's reason, read from its transcode decision endpoint. Any server's conversions get the same treatment; Plex is the one that needed it.
* Changed download errors to keep the HTTP status, so the cache can tell a server failing on its side from a bad request or a dropped connection.
* Added groups to smart playlist rows, as in iTunes: "…" on a row adds a "Match any of" (or all) line with its own rules, set in under it with a bar. That covers "and" mixed with "or" both ways, like `rating > 3 and (genre is blues or genre is jazz)` and `(a and b) or (c and d)`, and such queries saved as text now open as rows. One level deep; a group inside a group stays text.
* Fixed drop-down lists (the smart playlist field list, and every other choice list in the window) not scrolling. They're a scrolling list of our own instead of Slint's menu, which didn't scroll: a list taller than the screen ran off it, and its first and last choices couldn't be reached. The list stays between the system bars on a phone, opens with the current choice in view, and has taller rows on a touch screen.
* Changed the README: the limitation about smart playlists being typed rules now only applies to the terminal app.
* Added tests: a conversion the server fails on once is asked again, and one it keeps failing on comes down as the original; Plex's decision codes read as its reasons; groups in the form write and read back both ways, and rows and groups come and go as they should.

Why: Some Plex songs failed with HTTP 500 and were skipped; the rules editor couldn't mix "and" with "or" like the text could; the field list didn't scroll, so its ends were out of reach on a phone.

## 2026.11.14 - V3.5.0 - UX overhaul, Settings on Android, open Settings groups - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.5.0)

* Removed what does nothing on a phone from Settings on Android: the Desktop group (Tray icon, Close to tray), the iPod group (iPod sync is off on Android), the Files group (paths inside the app's private storage, which nothing on the phone can open), Sample format and Dither (AAudio always takes float), and Hold on metered connections (it asks NetworkManager, which Android doesn't have). Help text there drops "Window only, not the TUI", and Bit-perfect device says USB DAC instead of sound card. The filter is one function at the end of the Settings rows, `for_android`, so the desktop and terminal apps are unchanged.
* Changed an open Settings group's rows to be indented under its name and sit on one panel in the theme's idle-selection color (`sel-idle`), with rounded corners under the last row. Hover and selection show on the panel a step up, in the raised color, since the panel already uses the idle-selection one.
* Fixed the page height counted for an open group's header where the page scrolls as one. It was 40 px instead of its 50.
* Added tests: Android's Settings rows without the desktop-only groups and keys and without the desktop help text, with what works on a phone still there; the last row of each open group marked for the rounded corners.

Why: Asked to remove the desktop-only settings from the Android app, hide the Files section there, indent the options in each Settings group and give the open group the idle-selection background.

## 2026.11.14 - V3.4.0 - Fixed New code in remote control, and Snapcast rooms turning off - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.4.0)

* Fixed New code in remote control needing a second click. It used to stop the server and start it again on the same port, but the old server's listening thread held the port for up to 50 ms after it was told to stop, so the restart failed with "port is taken" and a second click was needed. A running server now takes the new code in place, and stopping a server waits for that thread, so turning it off and on or changing its port also works at once.
* Fixed Snapcast rooms that couldn't be turned off when the snapserver's only stream is Patina's. Before, off had nowhere to move the room, said "the snapserver has no other stream to go back to", and the toggle flipped back on. Now PatinaPlayer adds a silent "Patina-idle" stream (a TCP source one port above Patina's that nothing sends to) and parks the room there. A real stream is still picked first: the one the room had, else any other the snapserver has. The room's volume and mute are left alone.
* Added tests: a new code and a restart on the same port taking effect at once; the idle stream added when there's no other, reused when it's there, and passed over for a real stream.

Why: New code claimed the port was taken and needed a second click; no Snapcast room could be turned off.

## 2026.11.14 - V3.3.0 - Fixed Plex original files - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.3.0)

* Fixed Plex songs that failed as the original file. Before each download the app asks Plex for the song's file again, with `checkFiles=1`. The file's key carries a timestamp that changes when Plex reads the file again, so the one saved at sync could go stale. And when Plex says it can't find or open the file on its side, the note says that and names the file, instead of the download failing with HTTP 500. The synced key is the fallback if the question itself fails.
* Added tests: a Plex file Plex can't open naming itself.

Why: An original file could fail with HTTP 500 once Plex had read it again.

## 2026.11.14 - V3.2.0 - Source picker, fixes for Plex and Now Playing on Android - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.2.0)

* SECURITY: Fixed connection errors including the URL, which had the server's token in it.
* Added a source picker at the top of the sidebar (in the drawer on Android): All sources, Local, or one server. Artists, Albums, Songs, Genres, Folders, search, smart playlists and mixes show only what's in it; the queue and playlists show everything. The pick is kept in the config (`[library] scope`). Android Auto follows it. In the terminal app `B` steps through them and the status bar shows which. Settings, Library has the same choice as Browse.
* Added All sources, which shows an album more than one source has once, from the first source in Source order (Settings, Library; `local, plex` to start, then the rest). Albums of one source never hide each other. A server that can't be reached drops to the back, so a shared album shows from a source that can play it. Mixes follow the picked source but keep every copy, since they already choose one playable copy of each song.
* Changed Plex conversions to Opus, the codec Plex's own players get: 96, 128, 192 or 256 kbps, in Matroska over plain HTTP, the target Plex's Chromecast profile uses. MP3 320 stays, over HLS. The labels said AAC before.
* Fixed Plex not converting at all. The transcode request now carries the client's platform and device, without which Plex can't find a profile.
* Changed HLS downloads to follow `#EXT-X-MAP` init segments, so fragmented MP4 streams join into a playable file.
* Changed a server song that won't play to say why instead of FFmpeg's "I/O error", whether it fails to start or breaks off partway: the download's error (the server's status, like HTTP 401), or the reader's (the download stalled, a range request failed). Connection errors now carry their cause (a refused connection, an untrusted certificate) where before they only said "error sending request". Every such failure is also logged as a warning, so `adb logcat` shows it.
* Fixed Plex losing its connection: a missed ping is asked again on a fresh connection two seconds later before the server is called offline; a Plex call that drops halfway is tried once more (not for creating a playlist); idle connections are let go after 15 seconds, before a phone's network or the server drops them under the app; the ping asks `/identity` with the full X-Plex headers and token, and checks it's still the same server.
* Fixed one Plex playlist that won't load stopping the others. When playlists fail the reason shows as a note instead of only in the log.
* Fixed Add by hand on the Plex page not asking for the token on Android. The phone's text prompt only carried two fields, so the token never got asked for and adding failed with "a token is needed". The token field is hidden as you type.
* Fixed the system navigation buttons covering part of Now Playing and other screens on Android. The app now reads the system bars' insets from Android and pads by whichever is bigger, those or Slint's own safe area, so the lyrics, cast and queue row sits above the buttons.
* Added tests: a failed download's reason reaching the player; the scope picking one source, all of them with each album once by order, search and smart playlists in scope, following library changes, an unknown server showing nothing, and the scope through the browser and Settings; Opus and MP3 transcode URLs with the platform; HLS init segments with the token carried.

Why: Asked for a way to browse one source or all of them together, with my suggested defaults; Plex songs played from Folders gave "IO error"; Plex playlists didn't show; the Plex server showed as not connected after a few minutes open; Plex should convert to Opus, not AAC or MP3; manual Plex add on Android had no token field; and the navigation buttons covered Now Playing's bottom row.

## 2026.11.14 - V3.1.0 - Drive screen, folded Settings, library backup - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.1.0)

* Added the Drive screen: with Minimal UX while driving on (the default) and the phone in car mode, the app shows a car-style screen in place of the usual one, the way Android Auto lays things out. The cover, the song in big type, a thick progress bar, previous and next at 92 px and play at 124 px, and the heart, shuffle and volume down and up under them. A swipe left or right anywhere on it skips. Landscape puts the cover beside the buttons. Full app shows the whole app until driving ends; a Drive button in the corner brings the Drive screen back.
* Changed Settings to be folded into its groups (Library, Appearance, Playback, Output, Bit-perfect, Leveling and the rest), all closed when it opens, each showing how many settings it holds. Tap one, or press Enter on it, to open or fold it. Open all and Fold all sit at the top. The Sources pages and the EQ and Amp views stay as they were.
* Added Back up the library, in Settings, Library: a copy of the library database made with SQLite's VACUUM INTO, consistent even while the app is using it. On Android it's written to the app's cache and handed to the system's save dialog (ACTION_CREATE_DOCUMENT), so it can go to Downloads, a cloud drive or a USB stick, then the scratch copy is deleted. On the desktop and in the terminal app it saves to Downloads (or the path typed) as patinaplayer-library-YYYY-MM-DD-HHMM.db.
* Added tests: Settings opens folded with only groups, opening one shows its rows and only its rows, and it folds again; a backup made while the library is open opens as a library with the same songs, and a second one replaces the first.

Why: Asked for Minimal UX while driving to look like Android Auto's simple screen with big buttons and swiping, a way to back up the library database out of the app's private folder on Android, and Settings to be collapsible groups that start collapsed now that it's grown busy.

## 2026.11.14 - Plex, Icecast, Snapcast rooms, Sources pages, Android back gesture fix

* Added Plex Media Server as a fourth kind of server, written to Plex's published API (developer.plex.tv/pms) and checked call by call against it and the community OpenAPI spec. Music libraries sync into the index like the other servers, songs stream as the original file, ratings go both ways (out of ten in Plex), playlists come across and changes go back, and Plex's smart playlists come across read-only.
* Added signing in to Plex. It follows "Authenticating with Plex", Option 1: an Ed25519 device key, its public half sent as a JWK with a PIN, the PIN entered at plex.tv/link, then polled with a JWT signed by the key, which returns a 7-day Plex JWT. It's refreshed a day before it runs out with a signed nonce, at connect and while connected, and saved back to the keyring. A classic X-Plex-Token with an address works too, without plex.tv.
* Added finding a Plex server's addresses through plex.tv: the one that worked last first, then local, then internet, then Plex's relay. Every request sends the X-Plex headers the docs list and X-Plex-Pms-Api-Version 1.1.1; lists are paged with both X-Plex-Container headers.
* Added plays and Now Playing in Plex through the timeline: a report every ten seconds while playing, every thirty while paused, and on every pause, resume and stop, with a playback session id. Plex counts the play itself near the end of the song, as with its own players. The docs give POST; a server that only takes GET gets GET.
* Added conversions through Plex's universal transcoder as HLS, the only way its docs offer it; the cache downloads the segments into one file. MP3 is asked for through the client profile, AAC otherwise.
* Added Plex Pass features, one switch per server and off by default: similar songs from sonic analysis (`/nearest`) for mixes, lyrics from the song's lyric stream, loudness from the audio stream's gain. Off, or without Plex Pass on the server, mixes, lyrics and leveling work as for any other server.
* Added Icecast servers: every live mount on the server, from its status page, plays as a station on the Icecast page and in Radio, read again every five minutes. Stream addresses use the address you typed, since Icecast's own often say localhost.
* Added Snapcast rooms: the Snapcast page lists the snapclients and puts PatinaPlayer in the rooms you pick, through the control protocol. A room sharing a group is moved to a group of its own first, so the rest keep playing what they were; turning it off sets it back to the stream it had. Per-room volume. Turning the first room on starts playing on that snapserver.
* Added Sources pages: Plex, Subsonic & Ampache, DLNA, Icecast and Snapcast each have a page in the sidebar under Sources, holding what used to be in Settings, Servers and the Snapcast server row. Servers no longer each take a sidebar row; their songs are in the views, and their folders under Folders.
* Fixed Back on Android. The manifest opted into predictive back with no callback registered, so from Android 13 the system swallowed the gesture: inside an album nothing happened, and at the top the app closed. Back now closes what's open, goes up a level, and at the top a swipe in from the left pulls the sidebar out (Android 14 tells the edges apart).
* Added tests: a stand-in plex.tv and Plex server that check each request against the docs (headers, methods, paging, the device JWT's signature with the key from the PIN) for signing in, refreshing, finding a working address, syncing, streaming, ratings, the timeline, playlists and the Plex Pass features on and off; Icecast's status page as one mount or many; Snapcast routing through a stand-in control port; HLS playlists and their tokens; the Sources pages.

Why: Asked for Plex support with the Plex Pass features behind their own switch and everything checked against Plex's spec, Icecast as a source, per-room Snapcast control, the server setup out of Settings into its own sidebar entries, and the back gesture fixed.

## 2026.11.14 - V3.0.0 - Smart playlist editor, new tag fields, Artists grid, Minimal UX while driving, Snapcast setup fix - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V3.0.0)

* Changed the smart playlist editor to rows, like iTunes': Match all or any, a row per rule (field, condition, value) with − and + beside it, Limit to N songs, minutes, hours, MB or GB, and the order songs are picked or sorted by. Ratings are stars, ranges two boxes, ages a number and days, weeks, months or years. The count updates as anything changes. Edit as text switches to the text form for what rows can't show, and Edit as rules goes back when they fit. On a phone each row takes two lines.
* Added new fields for smart playlists: BPM, composer, grouping, category, comment (read from the tags), track and disc number, bit rate, channels, size in MB and date modified. The first scan after updating reads every local file's tags again to fill the new ones in. A comment stored as DESCRIPTION, as FFmpeg writes it, counts.
* Added limits by time and size: `limit 90 minutes`, `limit 2 hours`, `limit 700 mb`, `limit 4 gb`, taking songs in the playlist's order until the next wouldn't fit.
* Added three smart playlists every library starts with: One Star, Mid Tier (2 and 3 stars) and Best Rated (4 and 5).
* Changed Artists to show as a grid of big squares with the artists' pictures, like Albums. List, at the top of the view, goes back to rows.
* Fixed picking a snapserver not setting it up. PatinaPlayer asks it over its JSON-RPC control API (TCP 1705, or HTTP 1780) whether a TCP source is listening on the port it will use, and adds one ("Patina", server mode, 48000:16:2) with Stream.AddStream when there isn't, so it works with a snapserver in Docker that ignores the edited config. Picked while nothing plays, it's checked straight away: the note says it's ready and to set rooms to the Patina stream, or says which port didn't answer. Before, picking one while stopped did nothing at all until the next play.
* Added Minimal UX while driving on Android, on by default. When the phone is in car mode (Android Auto, or a driving mode that turns it on), the app switches to Minimal UX by itself and back after.
* Added tests: the form writing queries that read back as the same rows, any and all, half-filled rows, quoting, rules that stay text; time and size limits; the new fields from real files; the rating playlists; finding a snapserver's TCP source in its status, and adding one through a stand-in control port.

Why: Asked for an iTunes-style smart playlist editor with BPM, category and the rest, default playlists by stars, Artists as big squares like Albums, Minimal UX in driving mode, and the Snapcast stream not showing up because the snapserver in Docker uses its own config.

## 2026.11.14 - V2.9.0 - Fixed the visualizer crash, and the database locked at start - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V2.9.0)

* Fixed the app crashing when you turn on the visualizer, or open Now Playing with one already on. The visualizer read the audio tap before the renderer had written to it, got a sample rate of 0, and worked out FFT bins far past the end of the spectrum. A missing rate now counts as 48 kHz, and every band's bins are kept inside the spectrum whatever the rate.
* Fixed "library database: database is locked" at start: several threads open the database at once, and each set its busy timeout only after switching to WAL, which needs a lock. The one that lost the race failed at once instead of waiting. The timeout is now set first.
* Added tests: the analyzer at rate 0 (the case that crashed) and at rates from 1 Hz to 384 kHz.

Why: The visualizer crashed the app as soon as it was turned on, and it couldn't be opened again since the choice is saved; the locked database warning showed at start.

## 2026.11.13 - V2.8.0 - UX overhaul, Minimal UX, visualizer, cover backdrop

* Added Minimal UX, in Settings, Appearance: the bottom bar drops the limiter, EQ, amp, gain, bit-perfect and format badges, and the output device chip becomes an icon button beside cast and the sleep timer, with the device's name in its tooltip. Now Playing drops the format, the output line and the sound chain, and on a phone the Sound chain menu entry and the format chip go too.
* Added a visualizer on Now Playing, desktop and phone: clicking or tapping the cover steps through bars, mirrored bars, an oscilloscope, a ring of rays, and the plain cover. The renderer copies what it sends out into a small lock-free ring only while one is showing; a 2048-point FFT in log-spaced bars and the leveled wave are drawn at 30 frames a second. The style is kept (`[appearance] visualizer`) and is in Settings too. A long press or right-click on the cover still opens the cover menu.
* Changed the cover backdrop, set to show everywhere, to show through the queue and lyrics panels, the search box and the EQ and amp panels as well as the sidebar and bottom bar, and all of them let the same amount through, so nothing sits in the theme's flat color beside it.
* Changed the backdrop to stay readable whatever the cover: the brightest tenth of the blurred cover (the darkest, on a light theme) is checked against the theme's muted text, and as much of the theme's ground as needed is laid over it. A dark cover under a dark theme is left alone.
* Added tests: the scope tap's mono mix and wrap-around; a tone lighting its own bar, the bars falling in silence, a quiet wave leveled up; the backdrop veil on a white cover under light text and a black cover under dark text.

Why: Asked for a Minimal UX mode that hides the technical badges and Now Playing's sound details with the output device as its own button, a visualizer cycled by clicking the cover, the backdrop to cover the queue panel, search bar and other panels that stood out, and text that stays readable over light covers.

## 2026.11.13 - V2.7.0 - Play on another device, remote control, Android Auto queue, artist pictures, phone gestures - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V2.7.0)

* Added playing on another device: a cast button on the bottom bar and on Now Playing, and a last entry in the output picker, list the Chromecasts, DLNA renderers and Snapcast servers on the network. The sound still comes from the app's own player, after the EQ, the amp stack and leveling, so the queue, gapless and crossfades carry on. Chromecasts and DLNA renderers fetch a live 48 kHz WAV stream from a small HTTP server in the app; a snapserver gets the same PCM over TCP. Songs at other rates are resampled to 48 kHz on the way, and bit-perfect is off while it plays elsewhere. If the device fails, the player comes back to this one rather than trying it again on the next song.
* Added typing in a snapserver that doesn't announce itself, from the same list or Settings, Other devices (`[cast] snapcast`).
* Added remote control: with it on (Settings, Other devices), PatinaPlayer on a phone or another computer can steer this one: the song and its cover, play, pause, skip, seek, volume, mute, shuffle, repeat, the heart, and the queue, where tapping a song plays it. It needs the six-digit code shown in Settings; ten wrong codes in a minute lock everyone out for the rest of it. The player announces itself with mDNS, so the other side lists it by machine name, and the code from last time is kept.
* Added Control another player on the controlling side. It opens the other player's Now Playing, in the phone layout, over everything. Back or Escape closes it.
* Added a queue screen to Android Auto: the song playing, the five before it and the next ninety-five, with covers. Tapping one plays it.
* Added artist pictures in Artists, round: from the artist's folder (`artist.jpg`, `band.jpg`, `photo.jpg`, or `folder.jpg` above the albums), or from a Subsonic or Ampache server. Last.fm's grey star placeholder, which Subsonic servers pass on, counts as no picture. An artist with none is remembered for a week. Android Auto's Artists tab shows them too.
* Added Cover accent (Settings, Appearance): the play button, seek and volume bars and Now Playing's buttons take a strong color from the playing cover, picked by saturation and brightness and kept readable against the theme. A grey cover keeps the theme's color.
* Added phone gestures: swipe up on the bottom bar opens Now Playing, swipe down anywhere on Now Playing closes it (the page follows the finger), and swiping the cover left or right skips to the next or previous song.
* Added placeholder rows to a section opened for the first time, for a frame while it's read, instead of the window sitting still on the click. Covers still loading shimmer rather than showing the "no cover" mark. The app also comes up a little sooner, since the first section is read after the window shows.
* Added podcast speed and Skip silence where they were missing: the speed chip on the bottom bar still steps through the common speeds on a click, and right-click or a long press opens every speed and Skip silence. On a phone the chip is on Now Playing, beside the format, and a tap opens the menu.
* Added tests: a song played to a stand-in snapserver arrives in real time at 48 kHz (checked by its zero crossings) and the connection closes on the way back; the live WAV stream's header, a listener getting the blocks, and anything but the stream being refused; a DLNA renderer description and its escaped metadata; the remote control end to end (wrong code, pause, next, the queue, picking a song, volume, the heart); deferred section builds; artist pictures from the artist's folder.

Why: Asked for artist pictures, an accent color from the cover, phone gestures, loading placeholders, a queue in Android Auto, playing to a Chromecast, a DLNA renderer or Snapcast, controlling the desktop from the phone, and podcast speed and silence skipping where they were missing. No tag editing, as asked.

## 2026.11.13 - V2.6.0 - Android Auto fixes - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V2.6.0)

* Fixed album covers not showing in Android Auto's lists and grids. The rows had no pictures at all, which a grid draws as its broken-picture sign. Covers now go to the car through a small content provider (`ArtProvider`), the only way Android Auto takes them, made at 320 pixels from the same caches the window uses. An album with no cover gets a plain tile rather than the broken-picture sign.
* Added icons to the other rows: Shuffle everything, Favorites, Recently played, Recently added, Mixes, playlists, smart playlists, artists and folders.
* Changed the Albums tab to a list, each album with its cover beside it, or with one folder per letter on a big library; a letter, Recently added and an artist's albums open as a grid of covers.
* Fixed the wrong icons on the heart and shuffle buttons. They carry Media3's icon numbers, so newer Android Auto draws its own heart and shuffle icons for them. It drew a blank square and a circle in their place. The app's own icons stay for older versions.
* Added a limit to that provider. It serves only covers the car was handed in a list, by a key, never by a path, so nothing else on the phone can use it to read other files.

Why: In a real car, album covers didn't show in Albums and the heart and shuffle buttons worked but showed the wrong icons.

## 2026.11.13 - V2.5.0 - Phone Now Playing, cover backdrop, chosen covers, Android Auto, speed on big libraries - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V2.5.0)

* Changed Now Playing on a phone to take the whole screen and keep to what matters: the cover big, the song and artist with the heart, the seek bar with the format between the times, shuffle, back, a wide play button, next and repeat, a volume slider, and lyrics and the queue at the foot. Rating, Go to album, Go to artist, the cover and the sound chain are in the menu at the top. The wide window's Now Playing is as it was.
* Added Cover backdrop: the playing song's cover, blurred and faded down into the theme's own ground, behind Now Playing or behind every view. It goes over whichever theme is on. Settings, Appearance: Off (the default), Now Playing or Everywhere, and a strength from 10 to 100%. Everywhere lets a little of it through the sidebar and the bottom bar too.
* Added Find cover art and Cover from an image file, on albums, folders and songs (right-click, or long press on a phone), on the album header's cover and on Now Playing's cover. Find asks iTunes, Deezer and MusicBrainz (Cover Art Archive) and shows what they have as tiles to tap; the picture is fetched at its biggest. Either way it's saved as `album_art.jpg` or `album_art.png` in the album's folder, and the rows, the header, Now Playing and the backdrop show it straight away.
* Changed a cover you chose to win over art embedded in the files. A server album's folder, or a local one the app can't write to (most folders on Android, where it can only read music), keeps the cover in the app's own folder, filed under the album's folder path.
* Changed Android Auto to start without the app: connecting the car with the app closed starts the player in the background, with the last queue where it was. Before, the car could only say "Open PatinaPlayer on the phone". Opening the app afterwards takes over the same player, song and all, rather than starting a second one.
* Added a heart for the song playing and a shuffle button to Android Auto, beside the transport, each drawn as it is now.
* Changed Android Auto's tabs: Home (Shuffle everything, Favorites, Recently played, Recently added, Mixes), Artists, Albums, Playlists (smart playlists with the rest) and Folders. More than 200 artists or albums come as one folder per first letter. Albums and an artist's albums show as a grid. A car with room for four tabs gets Home at the top of Playlists, under its own heading. With one library folder, Folders opens straight into it.
* Added voice requests to Android Auto: "play Nirvana on PatinaPlayer" plays an artist or album named exactly, else the songs that match. Nothing said shuffles everything.
* Changed the album grid to build only the tiles near the screen. With 8,500 albums it built all of them, menus and all, on every visit: opening Albums went from 1.9 s to 0.2 s in a debug build on an 85,000 song library, and opening it again from 1.6 s to 0.08 s.
* Fixed a new song rebuilding every row of the open list. It only moves the playing mark. The queue keeps each entry's row until its tags change, so a shuffled library in the queue doesn't rebuild 85,000 rows per song either.
* Changed the last two big lists to keep their built rows: going back to Songs went from 0.64 s to 0.14 s on 85,000 songs.
* Fixed a scan's or a sync's progress rebuilding more than the sidebar's count. It used to rebuild the open view and the queue every time, which is what made the app crawl for the first minutes after opening while the library and the servers were checked.
* Changed a sync, a scan or a song played to the end to refresh only the view on screen; the others refresh when you open them. A sync also waits longer between refreshes when reading the open view is slow, so it never takes more than about a tenth of the time. A song played to the end changes the play count in place in a list of more than 2,000, rather than reading all of it again.
* Changed Settings to open at once: the sound cards and output devices are looked up on a thread of their own, and the rows fill in when the answer's in. Asking PipeWire took a round trip on the window's thread every time Settings opened.
* Changed covers to load newest request first, and to drop requests from rows scrolled past long ago, so the covers on screen when scrolling stops come first.
* Changed the library database to keep 32 MB in memory instead of SQLite's 2 MB, with sorts in memory, and a folder's subfolders are told apart with a hash set rather than a list search.
* Added `cargo run --release -p patina-core --example bigbench`, which times every view's query on a made-up 85,000 song library.
* Added tests: the cover search parsers, saving and replacing a chosen cover, a chosen cover winning over others, the backdrop settings, the car's tabs, letters and voice requests.

Why: Asked for a simpler phone Now Playing in the style of a screenshot, a cover backdrop over any theme, a way to find or upload missing covers, a heart and shuffle in Android Auto, buttons for artists, albums, playlists and folders there, Android Auto playback with the app closed, and a faster app on an 85,000 song library.

## 2026.11.13 - V2.4.0 - Leave-out box for smart playlists - Release [here](https://github.com/NullAngst/PatinaPlayer/releases/tag/V2.4.0)

* Added a second box to smart playlists, "Leave out songs where": any song its rules are true for is left out, whatever the first box says. Saved with the playlist, shown on its row as "… · leaving out …", and kept through renames and edits. In the terminal app it's the step after the first box.
* Changed the live check to say how many songs the second box left out ("Matches 1 track, 1 left out"), counted without the limit, so a leave-out rule that misses shows as 0.
* Added messages for mistakes in the second box. They start with "Leave out:", and sort or limit there is refused with a pointer to the first box.
* Fixed `isnt` on a text field and `not ( … )`, which dropped songs that didn't have the tag at all, since SQL treats a missing tag as neither true nor false. A missing tag now counts as not matching, so `artist isnt "the beatles"` keeps songs with no artist. The leave-out box works the same way.
* Changed the library database to version 10, which adds the second box's column. Existing smart playlists carry on with it empty.
* Added the second box, `=` for text and for year ranges (`year = 1960-1969`), and how songs without a tag are treated to the README.
* Added tests: the request's own rules (60s pop leaving out The Beatles written either way), a song without an artist kept on both sides, the left-out count with and without a limit, errors from the second box, saving, renaming, and SQL injection through the second box.

Why: Asked for a box of rules for songs to leave out, with year ranges usable alongside other rules. The tag fix came from making sure the second box couldn't lose untagged songs.

## 2026.11.13 - Sleep timer

* Added a sleep timer, from a moon button in the bottom bar and on Now Playing, or `Z` in the terminal app. Presets of 15, 30, 45, 60 and 90 minutes, the end of this song, or a time of your own: minutes, a length like 1h30, or a time of day like 23:30 or 11:30pm, with a live line saying when it will pause or what's wrong with what was typed.
* Added a fade at the end. Over the last 30 seconds the volume comes down to -40 dB, then playback pauses and the volume is back for the next play. Bit-perfect output gets no fade, only the pause.
* Added "End of this song", which pauses just before the song ends, or where a crossfade into the next would start, so none of the next song plays. It isn't offered for radio, which has no end.
* Added the timer to the player thread, on the wall clock, so it keeps going with the window closed, the screen off, or the phone asleep. A time that passes while playback is already paused is dropped.
* Added the time left to Now Playing, the top of the timer's menu, the moon's tooltip and the terminal app's bottom line. "Sleep timer: paused" shows when it fires.
* Changed the volume slider to be a little shorter in a very narrow desktop window, so the moon and the percentage both fit.
* Added tests for the timer: parsing lengths, times of day and refusals, the fade curve, pausing on time and playing again after, stopping at the end of the song before the next starts, and a time that passes while paused.
* Fixed a race in the Android Auto test, which checked the playing song before the player had marked it.

Why: A sleep timer with a time of your own choosing was asked for. The test race turned up while running the full suite for it.

## 2026.11.12 - V2.3.0 - Picked-rows bar fix, widget theme

* Fixed presses going through the picked-rows bar. It takes every press that isn't on one of its buttons. A tap or long press on its "N picked" text, the gaps between buttons or its edge went through to the row underneath it.
* Changed the home screen widget to follow the app's theme: its ground, edge, text, buttons and play disc take the theme's colors, Material You included with the System theme. The app sends them whenever the theme changes, and the widget keeps them, so it stays in the theme after a restart. Before, it was always in Runout's colors.
* Changed the widget's background and play disc to white shapes tinted to the theme, since a widget can't recolor a view's background before Android 12 but can tint an image on every version.

Why: Long-pressing the picked-rows bar acted on the song underneath it, and the widget didn't match the app's theme.

## 2026.11.12 - V2.1.0 - Now Playing in the sidebar

* Added a row for Now Playing at the top of the sidebar, lit while it's open. The cover in the bottom bar still opens and closes it.
* Changed Now Playing to close when you go somewhere else: a sidebar row (even the view already underneath it), a search, Back or Forward, a breadcrumb, or Go to album or artist. Before, it stayed over the view you'd gone to until you closed it yourself.
* Changed the sidebar to light no other row while Now Playing is open, so it shows what's on screen.

Why: Now Playing was only reachable from the small cover in the bottom bar, and it blocked the view you'd just gone to.

## 2026.11.12 - Fixed the sizes of dialogs, buttons and bars

* Fixed dialogs not growing to fit their help line. The smart playlist dialog's four-line help was measured as one line, so the dialog came out too short and cut off its Cancel and Create buttons. The help line now sits in the dialog's own layout, which measures wrapped text at its real width.
* Fixed dialogs with fewer fields leaving an empty gap where the hidden fields were.
* Fixed icon-only buttons being wider than their icons. Their tooltip's text was counted in their width, so on a narrow window "Add to queue" and "Add to playlist" came out as wide as their labels with only an icon inside.
* Fixed the picked-rows bar not fitting a phone: below 600 px wide its buttons show only their icons (Pick all gets a check mark, Play next becomes Next), with the full labels as tooltips. Before, most of them were off the right edge.
* Fixed long text running out of the terminal app's text boxes. They show its end, with a "…" in front, so the cursor stays in view. Before, a long export path, server address or smart playlist rule ran off the edge.

Why: The smart playlist dialog was cut off at its bottom. Checking every wrapped text and narrow layout for the same kind of problem turned up the others.

## 2026.11.12 - New icon

* Changed the icon: a portable cassette player in cream, with an orange cassette and red trim on a dark brown tile. A simpler drawing of it is used at 16 to 32 px, where the full one's buttons and stripes blur.
* Fixed the AppImage having no icon. linuxdeploy put the SVG at the top of the AppDir, appimagetool only makes `.DirIcon` from a PNG, and it built the AppImage anyway with a warning, so file managers, Gear Lever and AppImageLauncher had no icon to show. The build now puts the 256 px PNG on top and fails if `.DirIcon` is missing.
* Fixed the generic icon under Wayland. The window tells the desktop its name (`patinaplayer`). On Plasma and GNOME under Wayland, the taskbar and window switcher find the icon through that name, and showed a generic one without it.
* Added the icon to the AppImage at 16, 22, 24, 32, 48, 64, 128, 256 and 512 px plus the SVG.
* Changed the tray icon to use the small drawing at 22 and 32 px, and its play/pause badge to use the icon's orange.
* Added an adaptive launcher icon on Android, so it fills the launcher's shape instead of sitting shrunk on a white circle, and a one-colour layer for Android 13's themed icons.
* Added packaging/make-icons.sh, which renders every PNG from the SVGs with rsvg-convert.

Why: The old icon didn't show on the AppImage or in the Wayland taskbar, and was asked to be replaced with a retro music player look. The cassette player was picked from six sketches, in the cassette sketch's colours.

## 2026.11.12 - V2.0.0 - Security patches

* Fixed smart playlist rules being able to overflow the parser's stack and crash the app, with ten thousand nested parentheses. Rules have limits now: 4000 characters, 200 conditions, 32 levels of parentheses or nots. Past them the rules get a plain message.
* Fixed a length like `99999999999999999:00` overflowing (a panic in debug builds). It's now reported as not a length.
* Added a test, smart_playlists_cannot_inject_sql: SQL injection payloads in every kind of value, SQL in place of fields, sort keys and the limit, a song whose tags are an attack, a saved playlist named as an attack, LIKE wildcards, nesting past the limits, and 4000 random rule strings that must either be turned away or run as valid SQL. It checks the library is untouched afterwards. Confirmed it fails if a value is ever pasted into the SQL or the LIKE escaping is dropped.
* Added how the rules reach the database to the README.
* Changed the libgpod wrapper to take typed handles instead of raw pointers, so nothing outside it touches libgpod's memory directly.

Why: Smart playlist rules look like SQL, so they needed checking for injection. They were already safe, since every value was a bound parameter and every field, operator and sort order came from a fixed list. The check found the two crash bugs above, and the test now keeps it that way.

## 2026.11.12 - UX overhaul, new features, release workflow

* BREAKING: Space in a list in the terminal app picks the row now, and doesn't pause. Use `c` or Ctrl+Space to pause.
* Added picking several rows at once: Ctrl-click and Shift-click (or Shift+Up and Shift+Down) on the desktop, Space in the terminal app, long press then Select then tap on a phone. Play, queue, add to a playlist, keep offline, send to an iPod, or remove from a playlist or the queue, all on the picked rows. A bar at the bottom counts them.
* Added dragging to reorder the queue and playlists by a grip on each row. On touch screens, tap the grip to lift a song and tap where it goes.
* Added a Now Playing view: big cover, song, album, artist, format, bit-perfect or not, the output, every stage of the sound chain touching the song, and lyrics beside it. Opens from the bottom bar's cover, or Ctrl+N in the terminal app.
* Added tooltips on every icon-only button.
* Added a Recently played view, grouped by day, with a Clear the history row. Albums and Songs sort by recently played.
* Added smart playlists: saved rules that keep themselves up to date, checked live as you type, with sort and limit.
* Added M3U, M3U8 and PLS import, matching entries to the library by path, then by folder and file name. M3U8 export of playlists, smart playlists, mixes, the queue and any song list.
* Added ListenBrainz listens and Now Playing alongside Last.fm, with the token in the keyring, a custom server address, and the same per-server app/server/both choice.
* Added Android Auto browsing: Shuffle everything, Favorites, Playlists, Smart playlists, Recently played, Mixes and Recently added.
* Added an Android home screen widget with the cover and back, play or pause, and next.
* Added iPod sync through libgpod: send songs, albums, playlists, smart playlists, mixes and Favorites, with conversion to Apple Lossless, AAC or MP3 by ffmpeg for what the iPod can't play. Take playlists and albums off, and eject.
* Added new keys to the terminal app: `U`, `H`, `S`, `E`, `<`, `>`, Ctrl+N and Ctrl+P.
* Changed the release workflow to run only from Run workflow on a tag that already has a release, fail in seconds with a clear message otherwise, attach files with `gh release upload --clobber`, and add a signed SLSA build provenance attestation to every APK. It no longer runs on a tag push.
* Changed CI to install libgpod4 so the iPod test runs there.
* Added new features, keys, config sections, and a Making a release section to the README.
* Added maintenance.md and changes.md.

Why: The feature list signed off on 2026.11.12. Acting on many songs at once and reordering by hand were the biggest gaps in daily use. The Now Playing view, history and smart playlists cover what people expect from a library player. Import/export, ListenBrainz, the iPod and the Android Auto and widget work let the library reach the places music gets played. The release workflow was switched to the release-first, run-on-a-tag flow so a build never happens or ships by accident.
