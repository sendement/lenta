#!/usr/bin/env python3
"""lenta module: frame generation. Three engines, all Vulkan layers that live
in a folder of their own and wake up only for the games they're told to:

- HaqEngine (BSD-3-Clause), https://github.com/Enotherms/HaqEngine
- MAKO Renderer (GPL-3.0-or-later) with the model "MAKO FG by Eugenio Segala"
  (CC BY-NC 4.0, its runtime is free for non-commercial use),
  https://github.com/eugeniosegala/MAKO
- lsfg-vk (CC BY-NC-ND 4.0, so its files stay exactly as they came),
  https://lsfg-vk.dev; needs the user's own Lossless Scaling from Steam

Nothing of theirs is in this file or comes with it: the module downloads the
authors' own release, a known version with a known checksum, when asked.

Settings go to files the engines read again while a game runs, so most of
them change at once; on, the engine and a bigger multiplier wait for the
game's next start.
"""
import hashlib
import json
import os
import re
import select
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request

DATA = os.environ.get("LENTA_MODULE_DATA", "/tmp/lenta-framegen")
DRY = bool(os.environ.get("LENTA_DRY_RUN"))
STATE = os.path.join(DATA, "state.json")
LOGS = os.path.join(DATA, "logs")
RU = False

ENGINES = {
    "haq": {
        "name": "HaqEngine", "version": "0.2.2", "size": 475313,
        "url": "https://github.com/Enotherms/HaqEngine/releases/download/v0.2.2/haqengine-0.2.2-x86_64-linux.tar.gz",
        "sha256": "70ae76329b7c0ad45a5298c497e1930f2083e264cc835cdfd2171cca08e4d795",
        "inside": "haqengine-0.2.2-x86_64-linux", "needs": "libhaqengine.so", "max": 4,
    },
    "mako": {
        "name": "MAKO FG", "version": "5.8.0", "size": 10074752,
        "url": "https://github.com/eugeniosegala/MAKO/releases/download/render-v5.8.0/MAKO-Renderer-v5.8.0-linux.tar.xz",
        "sha256": "707459407811da50830a39b91afaaac9eda1bb3a36d5bfa4d1c82a94602dbfc0",
        "inside": "", "needs": "bin/mako-launch", "max": 5,
    },
    "lsfg": {
        "name": "lsfg-vk", "version": "2.0.0", "size": 561348,
        "url": "https://builds.lsfg-vk.dev/lsfg-vk-2.0.0.tar.xz",
        "sha256": "08bdbdf373a111022df87dac7aa87e3b564bb841f961552e3ca85fea12b5aa74",
        "inside": "", "needs": "lib/liblsfg-vk-layer.so", "max": 4,
    },
}
DEFAULTS = {"on": False, "engine": "haq", "mult": 2, "cap": 30, "quality": "normal", "overlay": False}
CAPS = [0, 20, 24, 30, 36, 40, 45, 48, 60, 72, 80]


def t(en, ru):
    return ru if RU else en


# ---- files ---------------------------------------------------------------

def write(path, text):
    """In one step: an engine may be reading the file right now."""
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path))
    with os.fdopen(fd, "w") as f:
        f.write(text)
    os.chmod(tmp, 0o644)
    os.replace(tmp, path)


def read(path):
    try:
        with open(path, errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def read_json(path):
    try:
        return json.loads(read(path))
    except ValueError:
        return {}


def load():
    s = read_json(STATE)
    s.setdefault("games", {})
    for g in s["games"].values():
        # Paused only while the game it was paused in runs.
        if g.get("paused") and not os.path.exists(f"/proc/{g['paused']}"):
            del g["paused"]
            s["stale"] = True
    if s.pop("stale", False):
        save(s)
        write_settings(s)
    return s


def save(s):
    write(STATE, json.dumps(s, indent=1, ensure_ascii=False))


def profile_of(key):
    """A name for the game in the engines' files."""
    return "lenta-" + "".join(c if c.isascii() and c.isalnum() else "_" for c in key)


# ---- engines -------------------------------------------------------------

def home_of(e):
    return os.path.join(DATA, "engines", e)


def installed(e):
    """The version on disk, or None."""
    if not os.path.exists(os.path.join(home_of(e), ENGINES[e]["needs"])):
        return None
    return read(os.path.join(home_of(e), ".version")).strip() or None


def lossless():
    """The library lsfg-vk takes its model from: in Lossless Scaling, on its branch "lsfg-vk"."""
    roots = [os.path.expanduser(p) for p in ("~/.local/share/Steam", "~/.steam/steam",
                                             "~/.var/app/com.valvesoftware.Steam/.local/share/Steam")]
    for root in list(roots):
        roots += re.findall(r'"path"\s+"([^"]+)"', read(os.path.join(root, "steamapps", "libraryfolders.vdf")))
    for root in roots:
        dll = os.path.join(root, "steamapps", "common", "Lossless Scaling", "lsfg-vk.dll")
        if os.path.exists(dll):
            return dll
    return None


def ready(e):
    return bool(installed(e)) and (e != "lsfg" or bool(lossless()))


def progress_file(e):
    return os.path.join(DATA, f"download-{e}.json")


def progress(e):
    """The download going on ({"at": 0…1}), or what went wrong ({"error"})."""
    p = read_json(progress_file(e))
    if "at" in p and not alive(p.get("pid")):
        return {"error": t("the download was cut short", "загрузка прервалась")}
    return p


def alive(pid):
    return bool(pid) and b"framegen.py" in (read(f"/proc/{pid}/cmdline") or "").encode()


def say(e, **p):
    write(progress_file(e), json.dumps({"pid": os.getpid(), **p}))


def fetch(e):
    """Downloads and unpacks an engine (a process of its own: it may take longer than
    lenta waits for an answer)."""
    it = ENGINES[e]
    base = os.path.join(DATA, "engines")
    os.makedirs(base, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix=".new-", dir=base)
    try:
        say(e, at=0)
        pack, sha, got, told = os.path.join(tmp, "pack"), hashlib.sha256(), 0, 0
        req = urllib.request.Request(it["url"], headers={"User-Agent": "lenta-module"})
        with urllib.request.urlopen(req, timeout=40) as r, open(pack, "wb") as f:
            while part := r.read(1 << 16):
                f.write(part)
                sha.update(part)
                got += len(part)
                if got > it["size"]:
                    break
                if time.monotonic() - told > 0.4:
                    told = time.monotonic()
                    say(e, at=got / it["size"])
        if sha.hexdigest() != it["sha256"]:
            raise ValueError(t("the file isn't the one expected (checksum)", "скачан не тот файл (контрольная сумма)"))
        out = os.path.join(tmp, "out")
        with tarfile.open(pack) as tar:
            tar.extractall(out, filter="data")
        tree = os.path.join(out, it["inside"]) if it["inside"] else out
        if not os.path.exists(os.path.join(tree, it["needs"])):
            raise ValueError(t("the archive isn't as expected", "в архиве не то, что ожидалось"))
        if e == "haq":
            # Its installer would put the layer among the user's; ours is
            # seen only by the games started with its folder named.
            text = read(os.path.join(tree, "haqengine.json.in"))
            lib = os.path.join(home_of(e), it["needs"])
            write(os.path.join(tree, "layers", "haqengine.json"),
                  text.replace('"@LIBRARY_PATH@"', json.dumps(lib)))
        write(os.path.join(tree, ".version"), it["version"])
        old = os.path.join(tmp, "old")
        if os.path.exists(home_of(e)):
            os.rename(home_of(e), old)
        os.rename(tree, home_of(e))
        os.unlink(progress_file(e))
    except Exception as err:  # whatever it was, the page says it
        write(progress_file(e), json.dumps({"error": str(err)}))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def start_fetch(e):
    if DRY:
        return {"toast": "Dry run: " + ENGINES[e]["url"]}
    if not alive(progress(e).get("pid")):
        p = subprocess.Popen([sys.executable, os.path.abspath(__file__), "--fetch", e, "ru" if RU else "en"],
                             start_new_session=True, stdin=subprocess.DEVNULL,
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        write(progress_file(e), json.dumps({"pid": p.pid, "at": 0}))
    return {}


def remove(s, e):
    """Only when no game starts with it: MAKO wraps the game's start."""
    using = [g.get("title") or k for k, g in s["games"].items() if g.get("on") and g.get("engine", DEFAULTS["engine"]) == e]
    if using:
        return {"toast": t("First turn it off in: ", "Сначала выключите в играх: ") + ", ".join(using)}
    if DRY:
        return {"toast": "Dry run: rm " + home_of(e)}
    shutil.rmtree(home_of(e), ignore_errors=True)
    return {"toast": t("Removed", "Удалено")}


# ---- the engines' settings -----------------------------------------------

BEGIN, END = "# >>> lenta: frame generation (rewritten by lenta)", "# <<< lenta"


def haq_conf():
    if DRY:
        return os.path.join(DATA, "haqengine.toml")
    base = os.environ.get("XDG_CONFIG_HOME") or os.path.expanduser("~/.config")
    return os.path.join(base, "haqengine", "conf.toml")


def write_settings(s):
    """The engines' files from the games' settings."""
    mine = [BEGIN]
    mako = ["# Written by lenta's frame generation module.", "version = 2", "", "[global]", "allow_fp16 = true"]
    lsfg = ["# Written by lenta's frame generation module.", "version = 2", "", "[global]", "allow_fp16 = true"]
    if dll := lossless():
        lsfg.append("dll = " + json.dumps(dll, ensure_ascii=False))
    for key, g in s["games"].items():
        g = {**DEFAULTS, **g}
        name, on = profile_of(key), g["on"] and not g.get("paused")
        if g["engine"] == "haq":
            mine += [f'[game."{name}"]',
                     f'mode = "{"quality" if g["quality"] == "high" else "battery"}"',
                     f'multiplier = {int(g["mult"]) if on else 1}',
                     f'cap = {int(g["cap"]) if on else 0}',
                     f'overlay = {int(on and g["overlay"])}']
        elif g["engine"] == "lsfg":
            lsfg += ["", "[[profile]]", f'name = "{name}"', "active_in = []",
                     f'multiplier = {int(g["mult"]) if on else 1}',
                     f'flow_scale = {({"light": 0.6, "high": 1.0}).get(g["quality"], 0.8)}',
                     f'performance_mode = {str(g["quality"] == "light").lower()}']
        else:
            mode = {"light": "performance", "high": "quality"}.get(g["quality"], "balanced")
            mako += ["", "[[profile]]", f'name = "{name}"', "active_in = []",
                     f'frame_generation_enabled = {str(bool(on)).lower()}',
                     'frame_generation_model = "mako-fg"',
                     f'multiplier = {int(g["mult"])}', f'base_fps_cap = {int(g["cap"])}',
                     f'mako_fg_mode = "{mode}"', f'overlay = {str(bool(on and g["overlay"])).lower()}']
    mine.append(END)
    # HaqEngine has one file for everyone: what others wrote there stays.
    old = read(haq_conf())
    rest = re.sub(re.escape(BEGIN) + r".*?" + re.escape(END) + r"\n?", "", old, flags=re.S)
    new = rest.rstrip("\n") + "\n" if rest.strip() else ""
    if len(mine) > 2:
        new += ("\n" if new else "") + "\n".join(mine) + "\n"
    if new != old:
        write(haq_conf(), new)
    write(os.path.join(DATA, "mako.toml"), "\n".join(mako) + "\n")
    write(os.path.join(DATA, "lsfg.toml"), "\n".join(lsfg) + "\n")


def launch_of(key, g):
    """What lenta adds to the game's start ({"game": key} alone: nothing)."""
    g = {**DEFAULTS, **g}
    e = g["engine"]
    if not g["on"] or not ready(e):
        return {"game": key}
    if e == "haq":
        os.makedirs(LOGS, exist_ok=True)
        return {"game": key, "wrap": [], "env": {
            "HAQENGINE": "1", "HAQENGINE_PROFILE": profile_of(key),
            "HAQENGINE_LOG": os.path.join(LOGS, profile_of(key) + ".log"),
            "VK_ADD_IMPLICIT_LAYER_PATH": os.path.join(home_of(e), "layers"),
            # Gamescope's layer would show only the newest frame.
            "ENABLE_GAMESCOPE_WSI": "0"}}
    if e == "lsfg":
        return {"game": key, "wrap": [], "env": {
            "LSFGVK_CONFIG": os.path.join(DATA, "lsfg.toml"), "LSFGVK_PROFILE": profile_of(key),
            "VK_ADD_IMPLICIT_LAYER_PATH": os.path.join(home_of(e), "share", "vulkan", "implicit_layer.d"),
            "ENABLE_GAMESCOPE_WSI": "0"}}
    return {"game": key, "wrap": [os.path.join(home_of(e), "bin", "mako-launch")], "env": {
        "MAKO_CONFIG": os.path.join(DATA, "mako.toml"), "MAKO_PROFILE": profile_of(key)}}


def measured(key):
    """(real, shown, seconds ago) from HaqEngine's log of this game."""
    path = os.path.join(LOGS, profile_of(key) + ".log")
    last = re.findall(r"^(\d+) .*?real ([\d.]+) fps, out ([\d.]+) fps", read(path)[-20000:], re.M)
    if not last:
        return None
    at, real, out = last[-1]
    return float(real), float(out), time.time() - int(at)


def started(key):
    """The multiplier HaqEngine's buffers were made for: it can't go higher till the next start."""
    all_ = re.findall(r"^\d+ .*?swapchain \d+: \d+x\d+ .* gen generating \w+.*? (\d)x",
                      read(os.path.join(LOGS, profile_of(key) + ".log")), re.M)
    return int(all_[-1]) if all_ else None


def pause(s, key, pid):
    """Off and on again in the running game (`pid`), its next start untouched."""
    g = s["games"][key]
    if not pid:
        g.pop("paused", None)
    else:
        g["paused"] = pid
        # The next start must not find it paused: someone waits for the end.
        subprocess.Popen([sys.executable, os.path.abspath(__file__), "--until", str(pid)],
                         start_new_session=True, stdin=subprocess.DEVNULL,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def until(pid):
    try:
        fd = os.pidfd_open(pid)
        select.select([fd], [], [])
    except OSError:
        pass
    while os.path.exists(f"/proc/{pid}"):
        time.sleep(0.2)
    load()  # clears it


# ---- pages ---------------------------------------------------------------

def engine_items(e):
    """Download, progress or the version of an engine."""
    it, have, p = ENGINES[e], installed(e), progress(e)
    if "at" in p:
        return [{"type": "progress", "label": t(f"Downloading {it['name']}", f"Скачивается {it['name']}"),
                 "value": p["at"], "hint": f"{int(p['at'] * 100)}%"}]
    items = []
    if p.get("error"):
        items.append({"type": "text", "text": t("It didn't download: ", "Не скачалось: ") + p["error"]})
    if have != it["version"]:
        size = f"{it['size'] / 1e6:.1f}".replace(".", "," if RU else ".")
        items.append({"type": "button", "id": "fetch-" + e, "label": f"{it['name']} {it['version']}",
                      "hint": t(f"{size} MB from the author's page", f"{size} МБ со страницы автора"),
                      "text": t("Update", "Обновить") if have else t("Download", "Скачать")})
    if e == "lsfg" and not lossless():
        items.append({"type": "text", "text": t(
            "It needs Lossless Scaling, bought and installed in Steam: in its properties, under Betas, choose the branch lsfg-vk.",
            "Нужна Lossless Scaling, купленная и установленная в Steam: в её свойствах, в разделе «Бета-версии», "
            "выберите ветку lsfg-vk.")})
    return items


def hub(s):
    items = [{"type": "text", "text": t(
        "The engine draws frames between the game's own: 30 become 60. Turn it on for a game on its page. "
        "It suits games that hold a steady 30 to 60 FPS; the controls answer a little later.",
        "Движок дорисовывает кадры между настоящими: из 30 получается 60. Включается на странице игры. "
        "Подходит играм, которые ровно держат 30–60 FPS; управление отзывается чуть позже.")}]
    about = {
        "haq": t("Light, by Enotherms. BSD licence.", "Лёгкий, автор Enotherms. Лицензия BSD."),
        "mako": t("MAKO FG by Eugenio Segala. Heavier; some games freeze with it. GPL, the model is for "
                  "non-commercial use.",
                  "MAKO FG by Eugenio Segala. Тяжелее, некоторые игры с ним зависают. GPL, модель — для "
                  "некоммерческого использования."),
        "lsfg": t("The model of Lossless Scaling, by PancakeTAS. Some games freeze with it. For non-commercial use.",
                  "Модель из Lossless Scaling, автор PancakeTAS. Некоторые игры с ним зависают. Для некоммерческого "
                  "использования."),
    }
    for e, it in ENGINES.items():
        items += [{"type": "header", "text": it["name"]}, {"type": "text", "text": about[e]}]
        items += engine_items(e)
        if installed(e) and "at" not in progress(e):
            items.append({"type": "button", "id": "remove-" + e, "label": t("Installed", "Установлен") + " " + installed(e),
                          "text": t("Remove", "Удалить"), "danger": True})
    items.append({"type": "header", "text": t("On for", "Включена в играх")})
    on = sorted(((k, g) for k, g in s["games"].items() if g.get("on")), key=lambda x: x[1].get("title", "").lower())
    if not on:
        items.append({"type": "text", "text": t("No game yet.", "Пока ни в одной.")})
    for k, g in on:
        g = {**DEFAULTS, **g}
        items.append({"type": "link", "page": "g:" + k, "label": g.get("title") or k,
                      "value": f"{ENGINES[g['engine']]['name']} · {g['mult']}×"})
    items.append({"type": "text", "text": t(
        "Not for online games with anti-cheat: it may take any such layer for a cheat.",
        "Не включайте в сетевых играх с античитом: он может принять любой такой слой за чит.")})
    out = {"title": t("Frame generation", "Генерация кадров"), "items": items}
    if any("at" in progress(e) for e in ENGINES):
        out["refresh"] = 1000
    return out


def game_page(s, key, title, game):
    g = {**DEFAULTS, **s["games"].get(key, {})}
    e, on = g["engine"], g["on"]
    it, have = ENGINES[e], ready(e)
    out = {"title": title}
    if game and game.get("source") == "own" and "added" not in game:
        return {**out, "items": [{"type": "text", "text": t(
            "For programs added to lenta this needs lenta 0.12 or newer.",
            "Для программ, добавленных в Lenta, нужна Lenta 0.12 или новее.")}]}
    items = [{"type": "toggle", "id": "on", "label": t("Frame generation", "Генерация кадров"), "value": on,
              "disabled": not have and not on,
              "hint": t("From the game's next start", "Со следующего запуска игры") if have else
              t("Download the engine first", "Сначала скачайте движок")}]
    if on and game and game.get("launch") == "pending":
        items += [{"type": "text", "text": t(
            "Steam has to be restarted once for it to take effect (it keeps launch options while it runs).",
            "Чтобы заработало, Steam нужно один раз перезапустить: пока он запущен, параметры запуска не меняются.")},
                  {"type": "button", "id": "restart", "label": t("Restart Steam", "Перезапустить Steam"),
                   "text": t("Restart", "Перезапустить")}]
    items.append({"type": "choice", "id": "engine", "label": t("Engine", "Движок"), "value": e,
                  "options": [{"value": k, "label": v["name"]} for k, v in ENGINES.items()],
                  "hint": t(f"Some games freeze with {it['name']}. If so, choose HaqEngine.",
                            f"Некоторые игры с {it['name']} зависают. Тогда выберите HaqEngine.") if e != "haq" else
                  t("Light, a good first choice", "Лёгкий, с него лучше начать")})
    items += engine_items(e)
    if "at" in progress(e):
        out["refresh"] = 1000
    if have:
        items += [
            {"type": "choice", "id": "mult", "label": t("Multiplier", "Множитель"), "value": g["mult"],
             "hint": t("Changes at once", "Меняется сразу") if e == "lsfg" else
             t("Less: at once. More: from the game's next start.", "Меньше — сразу, больше — со следующего запуска игры"),
             "options": [{"value": m, "label": f"{m}×"} for m in range(2, it["max"] + 1)]},
            {"type": "choice", "id": "cap", "label": t("The game's own FPS", "Настоящих FPS"), "value": g["cap"],
             "options": [{"value": c, "label": str(c) if c else t("No limit", "Без ограничения")} for c in CAPS],
             "hint": t(f"On the screen: {g['cap'] * g['mult']}. The game must hold its own without dips.",
                       f"На экране будет {g['cap'] * g['mult']}. Игра должна держать свои без просадок.") if g["cap"] else
             t("Without a limit motion is less even", "Без ограничения движение менее ровное")},
            {"type": "choice", "id": "quality", "label": t("Quality", "Качество"), "value": g["quality"],
             "options": ([{"value": "light", "label": t("Light", "Лёгкое")}] if e != "haq" else []) +
             [{"value": "normal", "label": t("Normal", "Обычное")}, {"value": "high", "label": t("High", "Высокое")}],
             "hint": t("High costs the graphics more", "Высокое сильнее нагружает видеокарту")},
            {"type": "toggle", "id": "overlay", "label": t("Counter in the corner", "Счётчик в углу"),
             "value": g["overlay"], "hint": t("Real frames and those shown", "Сколько кадров настоящих и сколько на экране")},
        ]
        if e == "lsfg":
            # No counter and no limit of its own: the screen sets the pace.
            items = [i for i in items if i.get("id") not in ("cap", "overlay")]
            items.append({"type": "text", "text": t(
                "The pace is the screen's: at 120 Hz and 2× the game draws 60 of its own, at 60 Hz it draws 30. "
                "It must hold them without dips.",
                "Темп задаёт экран: при 120 Гц и 2× игра рисует 60 своих кадров, при 60 Гц — 30. "
                "Она должна держать их без просадок.")})
        m = measured(key) if on and e == "haq" else None
        if m:
            now = m[2] < 25
            items.append({"type": "info", "label": t("Now", "Сейчас") if now else t("Last time", "В прошлый раз"),
                          "value": f"{m[0]:.0f} → {m[1]:.0f} FPS"})
            if now:
                out.setdefault("refresh", 5000)
        items.append({"type": "text", "text": t(
            "Most of these change while the game runs. If the game has frame generation of its own (FSR, DLSS), "
            "that one is usually better: use one or the other. Not for online games with anti-cheat.",
            "Почти все эти настройки меняются прямо во время игры. Если в игре есть своя генерация кадров (FSR, DLSS), "
            "она обычно лучше: включайте что-то одно. Не для сетевых игр с античитом.")})
    out["items"] = items
    return out


def live(s, req):
    """For a shell over a running game, found by its profile's name (it is in the
    game's environment) and its process: what can be changed now. `state` is for a
    switch: {"on", "mult"}."""
    key = next((k for k in s["games"] if profile_of(k) == req.get("profile")), None)
    if not key:
        return {"items": []}
    g, iid, val = s["games"][key], req.get("id"), req.get("value")
    if req.get("op") == "set":
        if iid == "run":
            pause(s, key, 0 if val else req.get("pid"))
        elif iid in ("mult", "cap", "quality", "overlay"):
            g[iid] = val
        save(s)
        write_settings(s)
    g = {**DEFAULTS, **g}
    page = game_page(s, key, g.get("title"), None)
    items = [i for i in page["items"] if i.get("id") in ("mult", "cap", "quality", "overlay") or i["type"] == "info"]
    top = started(key) if g["engine"] == "haq" else None
    for i in items:
        if i.get("id") == "mult" and top:
            i["options"] = [o for o in i["options"] if o["value"] <= max(top, g["mult"])]
            i["hint"] = t("More: on the game's page, for its next start", "Больше — на странице игры, для следующего запуска")
    run = {"type": "toggle", "id": "run", "label": t("Frame generation", "Генерация кадров"),
           "value": not g.get("paused"), "hint": g.get("title") or ""}
    return {"title": t("Frame generation", "Генерация кадров"), "items": [run] + items, "refresh": 3000,
            "state": {"on": not g.get("paused"), "mult": min(g["mult"], top or g["mult"])}}


def answer(req):
    s = load()
    if req.get("page") == "live":
        return live(s, req)
    op, page, iid, val = req.get("op"), req.get("page") or "main", req.get("id") or "", req.get("value")
    game = req.get("game")
    key = game["key"] if game else page[2:] if page.startswith("g:") else None
    title = (game or {}).get("title") or s["games"].get(key, {}).get("title") or key
    out = {}
    if op == "press" and iid == "restart":
        return {"restart_steam": True}
    if op == "press" and iid.startswith("fetch-") and iid[6:] in ENGINES:
        out = start_fetch(iid[6:])
    if op == "press" and iid.startswith("remove-") and iid[7:] in ENGINES:
        out = remove(s, iid[7:])
    if op == "set" and key and iid in DEFAULTS:
        g = s["games"].setdefault(key, {})
        g["title"], g[iid] = title, val
        if iid == "engine":
            full = {**DEFAULTS, **g}
            g["mult"] = min(full["mult"], ENGINES[val]["max"])
            if val == "haq" and full["quality"] == "light":
                g["quality"] = "normal"
        save(s)
        write_settings(s)
        # An engine not downloaded yet: the game starts as it is until then.
        if iid in ("on", "engine"):
            out["launch"] = launch_of(key, g)
    elif key and game and s["games"].get(key, {}).get("on"):
        # Downloaded (or moved) since it was turned on.
        want = launch_of(key, s["games"][key])
        now = game.get("added")
        if now is not None and (now.get("env") or {}, now.get("wrap") or []) != (want.get("env", {}), want.get("wrap", [])):
            out["launch"] = want
    out.update(game_page(s, key, title, game) if key else hub(s))
    return out


if __name__ == "__main__":
    if sys.argv[1:2] == ["--fetch"]:
        RU = sys.argv[3:] == ["ru"]
        fetch(sys.argv[2])
    elif sys.argv[1:2] == ["--until"]:
        until(int(sys.argv[2]))
    else:
        ask = json.loads(sys.stdin.readline() or "{}")
        RU = ask.get("lang", os.environ.get("LENTA_LANG")) == "ru"
        print(json.dumps(answer(ask), ensure_ascii=False))
