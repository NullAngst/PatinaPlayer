# PatinaPlayer in Docker

This runs PatinaPlayer on a server without a screen, for people who want their music to come out of the speakers plugged into it. You pick what's playing in PatinaPlayer on your PC or phone.

It does one of three things, set by `CONTROL_PLAY`:

| `CONTROL_PLAY` | What the server is | In the app |
|---|---|---|
| `play` | A speaker. Your PC or phone sends it the sound, and nothing is kept on it. | **Play on a device** |
| `control` | A whole player, with its own library and queue. Your app shows it, and the music keeps going with your app closed. | **Control a device** |
| `both` | Both. Its own music pauses when somebody plays on it. | Either |

## What you need

- A Linux server with a sound card, and speakers in it. Docker Desktop on Windows and Macs can't reach the sound card, so it won't work there.
- Docker, and Portainer, Fleetling or `docker compose`, whichever you use.
- PatinaPlayer 5.1 or newer on your PC or phone, on the same network. To play on the server and other devices at once with **Output On**, it takes 5.4 or newer on both ends.

## Setting it up

1. Make a new stack and paste in [compose.yaml](compose.yaml). In Portainer that's Stacks, Add stack, Web editor. In Fleetling it's a new stack. Without either, save it in a folder of its own.
2. Set `PATINA_KEY` to a key of your own, and keep the quotes around it. DO NOT leave it at `change-me`: it won't start.
3. Pick `CONTROL_PLAY`. For `control` or `both`, take the `#` off the music line under `volumes` and put your music folder in front of the colon.
4. Deploy the stack, or run `docker compose up -d`.
5. Look at the log. It lists the sound cards and says which one it plays on:

   ```
   sound card: hw:CARD=PCH,DEV=0  (HDA Intel PCH: ALC257 Analog)
   sound card: hw:CARD=HDMI,DEV=3  (HDA Intel HDMI: HDMI 0)
   playing on plughw:CARD=PCH,DEV=0
   "homeserver" is ready on port 7373.
   ```

6. If that's the wrong card, set `PATINA_SOUND_CARD` to part of the right one's name (`usb`, `analog`) and deploy again.
7. In PatinaPlayer, press the remote button under the volume bar (in Classic and the Record Wall, open Settings, Remote control), and pick **Play on a device** or **Control a device**. Pick the server from the list, or type its address, like `192.168.1.20:7373`. Then type the key. The app remembers it from then on.

Now the server is playing your music. It starts again by itself when the server does.

To have it play together with your PC and the other rooms, leave `CONTROL_PLAY` at `play` or `both`, press **Output On** in PatinaPlayer and check the server there. Nothing has to be set for that here.

## When there's no sound

- **The log says the card's volume is off.** Servers without a desktop often start with the card muted. Set `PATINA_CARD_VOLUME: 80`.
- **It says the device is busy.** Something else on the server has the sound card. On a server with a desktop that's usually the desktop's own sound system, PipeWire or PulseAudio. Log out of the desktop, or turn the card off for it: in `pavucontrol`, Configuration, set the card to Off.
- **It stops when a laptop's lid closes.** The laptop went to sleep. Put `HandleLidSwitch=ignore` in `/etc/systemd/logind.conf`, then restart the laptop.
- **The app can't reach it.** Open port 7373 (TCP) in the server's firewall. With `ufw` that's `sudo ufw allow 7373/tcp`. If it answers by address but isn't on the list, open 5353 (UDP) too.

## The settings

All of them are environment variables. An empty one counts as not set.

| Variable | What it does | Not set |
|---|---|---|
| `CONTROL_PLAY` | `play`, `control` or `both` | `play` |
| `PATINA_KEY` | The key the app asks for, 6 characters or more | One is made up, and the log says it. With `play` it's another one after each start |
| `PATINA_NAME` | What the app calls it | The server's name |
| `PATINA_PORT` | The port it listens on | `7373` |
| `PATINA_SOUND_CARD` | A card from the log, or part of its name | The first that isn't HDMI |
| `PATINA_CARD_VOLUME` | The card's own volume, 0 to 100 | Left as it is |
| `PATINA_MUSIC` | The music folder inside the container | `/music` |

With `control` and `both`, the rest is set in the app while you control it. New code, in Settings there, replaces `PATINA_KEY` until you set another one here. The settings and the library are in the `patinaplayer` volume. The compose file gives it your music read-only, so take off `:ro` if you want to edit tags from the app.

What the app and the server say to each other is encrypted with the key. It's made for your own network, so don't open its port to the internet.

## Updating

Pull the new image and start it again: "Re-pull image and redeploy" in Portainer, or `docker compose pull && docker compose up -d`. Keep the app and the server on the same version for `control`.

## Building it yourself

From the top of the repository:

```bash
docker build -f docker/Dockerfile -t patinaplayer .
```

Then put `image: patinaplayer` in the compose file.
