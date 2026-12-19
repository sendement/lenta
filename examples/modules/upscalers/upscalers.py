#!/usr/bin/env python3
"""lenta module: upscalers for games that have DLSS, FSR or XeSS of their own.

- OptiScaler (GPL-3.0), https://github.com/optiscaler/OptiScaler: the game
  asks for its upscaler, another one answers.
- ANR FG by Apex Compute (beta, closed), https://github.com/apex-compute/ANR:
  frame generation in place of the game's own. It comes with a newer
  OptiScaler, which takes the place of the one above.
- HelixSR by lonewolf0622 (freeware, closed), https://github.com/lonewolf0622/HelixSR:
  its frame generation and its FSR 4, with an OptiScaler of its own (GPL-3.0).
  Its DLSS is left out: that one has to be built from NVIDIA's library.

Nothing of theirs is in this file or comes with it: the module downloads the
authors' own release, a known version with a known checksum, when asked.

In the game's folder everything is new: one library next to the game's
program, OptiScaler.ini and the folder OptiScaler. No file of the game is
replaced (a name taken is left alone), so removing is deleting those.
"""
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
import zipfile

DATA = os.environ.get("LENTA_MODULE_DATA", "/tmp/lenta-upscalers")
DRY = bool(os.environ.get("LENTA_DRY_RUN"))
STATE = os.path.join(DATA, "state.json")
RU = False

PACKS = {
    "opti": {
        "name": "OptiScaler", "version": "0.9.5", "size": 70418897,
        "url": "https://github.com/optiscaler/OptiScaler/releases/download/v0.9.5/Optiscaler_0.9.5-final.20261116.7z",
        "sha256": "77e3ed76bed04e1fb32bacb5a72799ff172f3da22ed5231c0cf3e84fe6761662",
        "needs": ["OptiScaler.dll", "OptiScaler.ini"],
    },
    "anr": {
        "name": "ANR FG", "version": "V.B20", "size": 11729994,
        "url": "https://github.com/apex-compute/ANR/releases/download/FG-V.B20/anr-fg-V.B20-full.zip",
        "sha256": "999e8b08ac177749880d75018bbe02f6d184730bbd3bb13b68633860bf491598",
        "needs": ["game/dxgi.dll", "game/OptiScaler.ini",
                  "game/OptiScaler/custom/Apex Neural Rendering FG/dlssg/nvngx_dlssg.dll"],
    },
    "helix": {
        "name": "HelixSR", "version": "3.4.1", "size": 294792182,
        "url": "https://github.com/lonewolf0622/HelixSR/releases/download/v3.4.1/HelixSR-3.4.1.zip",
        "sha256": "31ab3fcee0aa385712c123c6717dc579c60aeaeff40f705dbe91753f96ac46da",
        "top": "HelixSR-3.4.1",
        "keep": ["helixsr-scaler", "LICENSE", "THIRD_PARTY_NOTICES.md", "SOURCE.md"],
        "needs": ["helixsr-scaler/OptiScaler.dll", "helixsr-scaler/OptiScaler.ini",
                  "helixsr-scaler/OptiScaler/custom/HelixSR-FG/dlssg/nvngx_dlssg.dll"],
    },
}
# Crashes on RADV when it starts, and at the game's start when it is the one chosen.
HELIX_SKIP = "HLX FSR 4 Full"
INI, SUB = "OptiScaler.ini", "OptiScaler"
# Names the game's program loads by itself; the first one free is taken.
PROXIES = ["dxgi.dll", "winmm.dll", "version.dll"]
UPSCALERS = {
    "fsr": {"Dx12Upscaler": "fsr31", "Dx11Upscaler": "fsr31_12", "VulkanUpscaler": "fsr31_12"},
    "xess": {"Dx12Upscaler": "xess", "Dx11Upscaler": "xess_12", "VulkanUpscaler": "xess"},
    "dlss": {"Dx12Upscaler": "dlss", "Dx11Upscaler": "dlss", "VulkanUpscaler": "dlss"},
}
HELIX_FSR = {"Dx12Upscaler": "ffx", "Dx11Upscaler": "ffx_12", "VulkanUpscaler": "ffx_12"}


def t(en, ru):
    return ru if RU else en


def nvidia():
    return os.path.exists("/proc/driver/nvidia/version")


# ---- files ---------------------------------------------------------------

def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path))
    with os.fdopen(fd, "w", newline="") as f:
        f.write(text)
    os.chmod(tmp, 0o644)
    os.replace(tmp, path)


def read(path):
    try:
        with open(path, errors="replace", newline="") as f:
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
    return s


def save(s):
    write(STATE, json.dumps(s, indent=1, ensure_ascii=False))


def set_ini(text, values):
    """`values`: {(section, key): value}. Only keys that are there: the two
    OptiScalers differ, and one doesn't know the other's."""
    out, sec = [], ""
    for line in text.replace("\r\n", "\n").split("\n"):
        if m := re.match(r"\s*\[([^\]]+)\]", line):
            sec = m[1]
        elif m := re.match(r"\s*([A-Za-z0-9_]+)\s*=", line):
            if (sec, m[1]) in values:
                line = f"{m[1]}={values[sec, m[1]]}"
        out.append(line)
    return "\n".join(out)


# ---- the game ------------------------------------------------------------

NOT_GAME = re.compile(r"crash|redist|setup|install|unins|prereq|launcher|helper|report|easyanticheat|battleye|"
                      r"dotnet|directx|config|benchmark|server|editor", re.I)
SKIP_DIRS = re.compile(r"^(_?commonredist|redist.*|engine|prerequisites|installers?|dotnet.*|directx|__.*|_.*)$", re.I)
CHEAT = {
    "easyanticheat": "Easy Anti-Cheat", "easyanticheat_eos": "Easy Anti-Cheat", "battleye": "BattlEye",
    "eaanticheat": "EA AntiCheat", "anticheatexpert": "AntiCheat Expert", "gameguard": "GameGuard",
    "xigncode": "XIGNCODE3", "equ8": "EQU8", "punkbuster": "PunkBuster", "nprotect": "GameGuard",
}


def bits64(path):
    """Is it a 64-bit Windows program."""
    try:
        with open(path, "rb") as f:
            if f.read(2) != b"MZ":
                return False
            f.seek(60)
            f.seek(struct.unpack("<I", f.read(4))[0])
            head = f.read(6)
            return head[:4] == b"PE\0\0" and struct.unpack("<H", head[4:])[0] == 0x8664
    except (OSError, struct.error):
        return False


def look(root):
    """What is in the game: {"exes": [its program's path, best first], "has": […], "cheat": name}."""
    exes, has, cheat = [], set(), None
    for d, dirs, files in os.walk(root):
        rel = os.path.relpath(d, root)
        depth = 0 if rel == "." else rel.count(os.sep) + 1
        if depth >= 9:
            dirs[:] = []
        for n in dirs + files:
            stem = n.lower().rsplit(".", 1)[0]
            cheat = cheat or CHEAT.get(stem) or next((CHEAT[k] for k in ("easyanticheat", "battleye", "eaanticheat")
                                                     if stem.startswith(k)), None)
        if SUB in dirs and os.path.exists(os.path.join(d, INI)):
            dirs.remove(SUB)  # ours or another tool's, not the game's
        skip = any(SKIP_DIRS.match(p) for p in rel.split(os.sep) if p != ".")
        for f in files:
            low = f.lower()
            if low == "nvngx_dlss.dll":
                has.add("dlss")
            elif low in ("nvngx_dlssg.dll", "sl.dlss_g.dll"):
                has.add("dlssg")
            elif low.startswith("libxess") and low.endswith(".dll"):
                has.add("xess")
            elif re.match(r"(amd_fidelityfx.*|ffx_fsr.*)\.dll$", low):
                has.add("fsr")
            elif low.endswith(".exe") and not skip and depth < 7 and not NOT_GAME.search(f):
                p = os.path.join(d, f)
                try:
                    size = os.path.getsize(p)
                except OSError:
                    continue
                ue = bool(re.search(r"-(win64|wingdk)-shipping\.exe$", low))
                exes.append((ue, size, p))
    exes = [p for _, _, p in sorted(exes, reverse=True) if bits64(p)]
    return {"exes": exes[:6], "has": sorted(has), "cheat": cheat}


def top(path):
    """The whole game's folder: for a program added by hand lenta knows only
    the one its program is in (…/Game/Project/Binaries/Win64)."""
    p = os.path.normpath(path)
    while os.path.basename(p).lower() in ("win64", "wingdk", "binaries", "bin", "bin64", "x64", "win_x64", "win-x64"):
        p = os.path.dirname(p)
    up = os.path.dirname(p)
    # Unreal: the project's folder has the engine's beside it.
    if p != os.path.normpath(path) and os.path.isdir(os.path.join(up, "Engine")):
        p = up
    return p


def looked(s, key, root):
    """`look`, kept for a while: folders may be big and the page asks often."""
    c = s.setdefault("looks", {}).get(key)
    if not c or c["root"] != root or time.time() - c["at"] > 600:
        c = {"root": root, "at": time.time(), **look(root)}
        s["looks"][key] = c
        save(s)
    return c


def playing(exe):
    """Proton has the game's program on the command line."""
    name = os.path.basename(exe).encode()
    for p in os.listdir("/proc"):
        if p.isdigit() and int(p) != os.getpid():
            try:
                with open(f"/proc/{p}/cmdline", "rb") as f:
                    args = f.read().split(b"\0")
            except OSError:
                continue
            if any(re.split(rb"[\\/]", a)[-1] == name for a in args[:3]):
                return True
    return False


# ---- packages ------------------------------------------------------------

def pack_dir(p):
    return os.path.join(DATA, "packages", p)


def have(p):
    d = pack_dir(p)
    if not all(os.path.exists(os.path.join(d, n)) for n in PACKS[p]["needs"]):
        return None
    return read(os.path.join(d, ".version")).strip() or None


def packs_of(kind):
    # ANR FG's package has OptiScaler alone: FSR and XeSS come from OptiScaler's.
    return {"anr": ["opti", "anr"], "helix": ["helix"]}.get(kind, ["opti"])


def unpack(pack, out):
    if zipfile.is_zipfile(pack):
        with zipfile.ZipFile(pack) as z:
            z.extractall(out)
        return
    os.makedirs(out)
    for tool in (["7z", "x", "-y", "-bd", "-o" + out, pack], ["7zz", "x", "-y", "-bd", "-o" + out, pack],
                 ["7za", "x", "-y", "-bd", "-o" + out, pack], ["bsdtar", "-x", "-f", pack, "-C", out]):
        if shutil.which(tool[0]):
            r = subprocess.run(tool, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
            if r.returncode:
                raise ValueError(t("it didn't unpack: ", "не распаковалось: ") + r.stderr.strip()[-200:])
            return
    raise ValueError(t("7-Zip is needed to unpack it: install the package 7zip",
                       "чтобы распаковать, нужен 7-Zip: установите пакет 7zip"))


def fetch(p, tell):
    it, base = PACKS[p], os.path.join(DATA, "packages")
    os.makedirs(base, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix=".new-", dir=base)
    try:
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
                    tell(got / it["size"])
        if sha.hexdigest() != it["sha256"]:
            raise ValueError(t("the file isn't the one expected (checksum)", "скачан не тот файл (контрольная сумма)"))
        out = os.path.join(tmp, "out")
        unpack(pack, out)
        if "top" in it:  # a folder around it all, and parts not needed here
            whole, out = os.path.join(out, it["top"]), os.path.join(tmp, "kept")
            os.makedirs(out)
            for n in it["keep"]:
                if os.path.exists(os.path.join(whole, n)):
                    os.rename(os.path.join(whole, n), os.path.join(out, n))
        if not all(os.path.exists(os.path.join(out, n)) for n in it["needs"]):
            raise ValueError(t("the archive isn't as expected", "в архиве не то, что ожидалось"))
        write(os.path.join(out, ".version"), it["version"])
        if os.path.exists(pack_dir(p)):
            os.rename(pack_dir(p), os.path.join(tmp, "old"))
        os.rename(out, pack_dir(p))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


# ---- in the game's folder ------------------------------------------------

def status(g):
    """None, "ok" or "gone" (an update of the game or a check of its files took it away)."""
    if not g or not g.get("dir"):
        return None
    return "ok" if all(os.path.exists(os.path.join(g["dir"], n)) for n in (g["proxy"], INI, SUB)) else "gone"


def copy(src, dst):
    """Takes no space of its own where the disk can share it (btrfs, xfs)."""
    if os.path.lexists(dst):
        raise ValueError(t("there is already such a file: ", "такой файл уже есть: ") + dst)
    subprocess.run(["cp", "--reflink=auto", "--no-preserve=mode", "--", src, dst], check=True)


def settings(g):
    up, helix = g.get("upscaler") or best(), g.get("kind") == "helix"
    v = {("Upscalers", k): x for k, x in (HELIX_FSR if helix and up == "fsr" else UPSCALERS[up]).items()}
    if helix:
        v["FrameGen", "FGInput"], v["FrameGen", "FGNvngxReplacement"] = "nvngxfg", "HelixSR-FG"
    v["Menu", "ShowFps"] = "true" if g.get("fps") else "auto"
    v["Menu", "FpsOverlayType"] = "2" if g.get("fps") else "auto"
    v["Libraries", "OptiDllPath"] = ".\\" + SUB
    v["Log", "LogToFile"], v["Log", "LogLevel"] = "true", "2"
    v["Hotfix", "CheckForUpdate"] = "false"
    return v


def best():
    return "dlss" if nvidia() else "fsr"


def clear(g):
    """Takes out what `put` put in; whatever else is there stays."""
    d = g["dir"]
    for n in [g["proxy"], INI, "OptiScaler.log"]:
        try:
            os.unlink(os.path.join(d, n))
        except FileNotFoundError:
            pass
    if os.path.isdir(os.path.join(d, SUB)):
        shutil.rmtree(os.path.join(d, SUB))


def put(g):
    """Into g["dir"], from the packages. A name already there is never touched."""
    d, opti, anr = g["dir"], pack_dir("opti"), pack_dir("anr")
    taken = [n for n in (INI, SUB) if os.path.lexists(os.path.join(d, n))]
    if taken:
        raise ValueError(t("OptiScaler is already there, put by something else: remove it there first",
                           "там уже есть OptiScaler, его поставило что-то другое: сначала удалите его там"))
    want = [g["as"]] if g.get("as") else PROXIES
    g["proxy"] = next((n for n in want if not os.path.lexists(os.path.join(d, n))), None)
    if not g["proxy"]:
        raise ValueError(t("the names it could load as are taken by other files: ",
                           "имена, под которыми он мог бы загрузиться, заняты другими файлами: ") + ", ".join(want))
    try:
        if g["kind"] != "helix":
            os.mkdir(os.path.join(d, SUB))
        if g["kind"] == "anr":
            main, ini = os.path.join(anr, "game", "dxgi.dll"), os.path.join(anr, "game", INI)
            subprocess.run(["cp", "-R", "--reflink=auto", "--", os.path.join(anr, "game", SUB, "custom"),
                            os.path.join(d, SUB)], check=True)
        elif g["kind"] == "helix":
            src = os.path.join(pack_dir("helix"), "helixsr-scaler")
            main, ini = os.path.join(src, "OptiScaler.dll"), os.path.join(src, INI)
            subprocess.run(["cp", "-R", "--reflink=auto", "--", os.path.join(src, SUB), d], check=True)
            shutil.rmtree(os.path.join(d, SUB, "custom", HELIX_SKIP), ignore_errors=True)
        else:
            main, ini = os.path.join(opti, "OptiScaler.dll"), os.path.join(opti, INI)
        for n in sorted(os.listdir(opti)) if g["kind"] != "helix" else []:
            if (n.endswith(".dll") and n != "OptiScaler.dll") or n == "fakenvapi.ini":
                copy(os.path.join(opti, n), os.path.join(d, SUB, n))
        write(os.path.join(d, INI), set_ini(read(ini), settings(g)))
        copy(main, os.path.join(d, g["proxy"]))
    except Exception:
        clear(g)
        raise
    g["version"] = PACKS[g["kind"]]["version"]


# ---- the work, in a process of its own -----------------------------------

def job_file(key):
    return os.path.join(DATA, "job-" + "".join(c if c.isascii() and c.isalnum() else "_" for c in key) + ".json")


def job(key):
    """{"at": 0…1, "what"} while it goes, {"error"} when it went wrong."""
    j = read_json(job_file(key))
    if "at" in j and b"upscalers.py" not in read(f"/proc/{j.get('pid')}/cmdline").encode():
        return {"error": t("it was cut short", "работа прервалась")}
    return j


def install(key, want):
    """Downloads what is missing and puts it in. `want`: the game's entry."""
    say = lambda **k: write(job_file(key), json.dumps({"pid": os.getpid(), **k}, ensure_ascii=False))
    try:
        for p in packs_of(want["kind"]):
            if have(p) != PACKS[p]["version"]:
                name = PACKS[p]["name"]
                say(at=0, what=name)
                fetch(p, lambda at: say(at=at, what=name))
        say(at=1, what="")
        s = load()
        old = s["games"].get(key)
        if old and old.get("dir"):
            clear(old)
        try:
            put(want)
        except Exception:
            want.pop("dir", None)
            s["games"][key] = want
            save(s)
            raise
        s["games"][key] = want
        save(s)
        os.unlink(job_file(key))
    except Exception as err:  # whatever it was, the page says it
        write(job_file(key), json.dumps({"error": str(err)}, ensure_ascii=False))


def start(key, want):
    write(job_file(key), json.dumps({"at": 0, "what": "", "pid": os.getpid()}))
    p = subprocess.Popen([sys.executable, os.path.abspath(__file__), "--install", key, "ru" if RU else "en"],
                         start_new_session=True, stdin=subprocess.PIPE,
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, text=True)
    write(job_file(key), json.dumps({"at": 0, "what": "", "pid": p.pid}))
    p.stdin.write(json.dumps(want))
    p.stdin.close()


# ---- pages ---------------------------------------------------------------

def mb(n):
    return f"{n / 1e6:.0f}"


def names(has):
    n = {"dlss": "DLSS", "fsr": "FSR", "xess": "XeSS", "dlssg": t("frame generation", "генерация кадров")}
    return ", ".join(n[k] for k in ("dlss", "fsr", "xess", "dlssg") if k in has)


def launch_of(key, g):
    if not g or not g.get("dir"):
        return {"game": key}
    return {"game": key, "wrap": [], "env": {"WINEDLLOVERRIDES": g["proxy"].removesuffix(".dll") + "=n,b"}}


def frames_on(key):
    """Is frame generation on for it in the module next door."""
    return bool(read_json(os.path.join(os.path.dirname(DATA), "framegen", "state.json")).get("games", {}).get(key, {}).get("on"))


def game_page(s, key, title, game):
    g, j = s["games"].get(key, {}), job(key)
    out = {"title": title}
    if "at" in j:
        what = j.get("what")
        return {**out, "refresh": 700, "items": [{
            "type": "progress", "value": j["at"], "hint": f"{int(j['at'] * 100)}%" if what else "",
            "label": t("Downloading ", "Скачивается ") + what if what else t("Putting it in", "Ставится в игру")}]}
    items, st = [], status(g)
    if j.get("error"):
        items.append({"type": "text", "text": t("It didn't work: ", "Не получилось: ") + j["error"]})
    root = (game or {}).get("install_dir")
    if not root or not os.path.isdir(root):
        return {**out, "items": items + [{"type": "text", "text": t("The game's folder isn't found.", "Папка игры не найдена.")}]}
    root = top(root)
    c = looked(s, key, root)
    if not st and c["cheat"]:
        return {**out, "items": items + [{"type": "text", "text": t(
            f"The game has anti-cheat ({c['cheat']}). Files put into it may get the account banned, so nothing is put here.",
            f"В игре есть античит ({c['cheat']}). За посторонние файлы могут заблокировать аккаунт, поэтому сюда ничего не ставится.")}]}
    if not st and not c["exes"]:
        return {**out, "items": items + [{"type": "text", "text": t(
            "No 64-bit Windows program found in the game's folder.", "В папке игры не нашлось 64-битной программы для Windows.")}]}
    items.append({"type": "info", "label": t("The game has", "В игре есть"), "value": names(c["has"]) or t("not found", "не найдено")})
    if not c["has"]:
        items.append({"type": "text", "text": t(
            "No DLSS, FSR or XeSS found. Without one of them it does nothing (some games have it inside the program, "
            "then it isn't seen here).",
            "DLSS, FSR и XeSS не нашлись. Без них мод ничего не даст (у некоторых игр они внутри программы, тогда их "
            "отсюда не видно).")})
    if st == "gone":
        items.append({"type": "text", "text": t("Its files are gone, probably after the game's update. Put it in again.",
                                                "Файлы мода пропали, скорее всего после обновления игры. Поставьте снова.")})
    kind = g.get("kind", "opti")
    if st != "ok":
        need = sum(PACKS[p]["size"] for p in packs_of(kind) if have(p) != PACKS[p]["version"])
        size = t(f"{mb(need)} MB to download", f"Скачать {mb(need)} МБ") if need else t("Already downloaded", "Уже скачан")
        items.append({"type": "button", "id": "install", "label": {"anr": "OptiScaler + ANR FG", "helix": "HelixSR"}.get(kind, "OptiScaler"),
                      "hint": size, "text": t("Install", "Установить")})
    else:
        if game.get("launch") == "pending":
            items += [{"type": "text", "text": t(
                "Steam has to be restarted once for it to take effect (it keeps launch options while it runs).",
                "Чтобы заработало, Steam нужно один раз перезапустить: пока он запущен, параметры запуска не меняются.")},
                      {"type": "button", "id": "restart", "label": t("Restart Steam", "Перезапустить Steam"),
                       "text": t("Restart", "Перезапустить")}]
        if g.get("version") != PACKS[kind]["version"]:
            items.append({"type": "button", "id": "install", "label": t("A newer version", "Есть новая версия"),
                          "hint": f"{g.get('version')} → {PACKS[kind]['version']}", "text": t("Update", "Обновить")})
    up = g.get("upscaler") or best()
    items.append({"type": "choice", "id": "upscaler", "label": t("Upscaler", "Апскейлер"), "value": up,
                  "options": ([{"value": "dlss", "label": "DLSS"}] if nvidia() else []) +
                  [{"value": "fsr", "label": "FSR 4 / 3"}, {"value": "xess", "label": "XeSS"}],
                  "hint": t("What draws when DLSS is chosen in the game's settings", "Что будет работать, когда в настройках игры выбран DLSS")})
    if kind != "opti" or "dlssg" in c["has"]:
        items.append({"type": "choice", "id": "frames", "label": t("Frame generation", "Генерация кадров"),
                      "value": "" if kind == "opti" else kind,
                      "options": [{"value": "", "label": t("None", "Нет")}, {"value": "anr", "label": "ANR"},
                                  {"value": "helix", "label": "HelixSR"}],
                      "hint": {"opti": t("ANR or HelixSR in place of the game's DLSS one", "ANR или HelixSR вместо той, что у DLSS в игре"),
                               "anr": t("A beta. In the game choose DLSS and frame generation 2×",
                                        "Бета. В самой игре выберите DLSS и генерацию 2×"),
                               "helix": t("Faster than ANR, draws at half size. In the game: DLSS and 2×",
                                          "Быстрее ANR, но рисует в половинном размере. В игре: DLSS и 2×")}[kind]})
    else:
        items.append({"type": "info", "label": t("Frame generation", "Генерация кадров"),
                      "value": t("the game has no DLSS one", "в игре нет генерации DLSS")})
    if kind != "opti" and frames_on(key):
        items.append({"type": "text", "text": t("Frame generation is also on in the tab Frames: keep one of the two.",
                                                "На вкладке «Кадры» тоже включена генерация: оставьте что-то одно.")})
    items.append({"type": "toggle", "id": "fps", "label": t("Counter in the corner", "Счётчик в углу"), "value": bool(g.get("fps")),
                  "hint": t("Also shows that it works", "Заодно видно, что мод работает")})
    if st != "ok" and len(c["exes"]) > 1:
        items.append({"type": "choice", "id": "exe", "label": t("The game's program", "Программа игры"),
                      "value": g.get("exe") if g.get("exe") in c["exes"] else c["exes"][0],
                      "options": [{"value": p, "label": os.path.relpath(p, root)} for p in c["exes"]]})
    items.append({"type": "choice", "id": "as", "label": t("Loads as", "Загружается как"), "value": g.get("as") or "",
                  "options": [{"value": "", "label": t("By itself", "Автоматически") + (f" ({g['proxy']})" if st and not g.get("as") else "")}] +
                  [{"value": p, "label": p} for p in PROXIES],
                  "hint": t("Try another if the game doesn't see it", "Попробуйте другое, если игра мод не видит")})
    if st:
        items.append({"type": "button", "id": "remove", "label": t("Remove from the game", "Убрать из игры"),
                      "hint": t("The game's own files were not changed", "Файлы самой игры не менялись"),
                      "text": t("Remove", "Убрать"), "danger": True})
    items.append({"type": "text", "text": t(
        "Changes take effect from the game's next start. The first start is long: the game sees another graphics card and "
        "builds its shaders anew. The menu of OptiScaler opens with the key Insert. Not for online games.",
        "Изменения действуют со следующего запуска игры. Первый запуск долгий: игра видит другую видеокарту и заново "
        "собирает шейдеры. Меню OptiScaler открывается клавишей Insert. Не для сетевых игр.")})
    out["items"] = items
    return out


def hub(s):
    items = [{"type": "text", "text": t(
        "Puts another upscaler in place of the game's own DLSS, FSR or XeSS. It is put in on a game's page.",
        "Ставит другой апскейлер на место DLSS, FSR или XeSS самой игры. Устанавливается на странице игры.")}]
    about = {
        "opti": t("FSR 4 and XeSS in games with DLSS, and the other way round. GPL-3.0.",
                  "FSR 4 и XeSS в играх с DLSS и наоборот. Лицензия GPL-3.0."),
        "anr": t("Neural frame generation by Apex Compute, a beta. Closed, free of charge.",
                 "Нейросетевая генерация кадров от Apex Compute, бета. Закрытая, бесплатная."),
        "helix": t("Frame generation by lonewolf0622, with its own FSR 4. Closed, free of charge.",
                   "Генерация кадров от lonewolf0622 и своя версия FSR 4. Закрытая, бесплатная."),
    }
    for p, it in PACKS.items():
        items += [{"type": "header", "text": it["name"]}, {"type": "text", "text": about[p]}]
        if v := have(p):
            items.append({"type": "button", "id": "forget-" + p, "label": t("Downloaded", "Скачан") + " " + v,
                          "hint": t("Games that have it keep it", "В играх, где он уже стоит, останется"),
                          "text": t("Delete", "Удалить"), "danger": True})
        else:
            items.append({"type": "info", "label": t("Not downloaded", "Не скачан"), "value": f"{it['version']} · {mb(it['size'])} " + t("MB", "МБ")})
    items.append({"type": "header", "text": t("In games", "Стоит в играх")})
    on = sorted(((k, g) for k, g in s["games"].items() if status(g)), key=lambda x: x[1].get("title", "").lower())
    if not on:
        items.append({"type": "text", "text": t("No game yet.", "Пока ни в одной.")})
    for k, g in on:
        items.append({"type": "info", "label": g.get("title") or k, "value": PACKS[g["kind"]]["name"] + " " + g.get("version", "")
                      if status(g) == "ok" else t("its files are gone", "файлы пропали")})
    return {"title": t("Upscalers", "Апскейлеры"), "items": items}


def answer(req):
    s = load()
    op, iid, val, game = req.get("op"), req.get("id") or "", req.get("value"), req.get("game")
    if not game:
        if op == "press" and iid.startswith("forget-") and iid[7:] in PACKS:
            if DRY:
                return {"toast": "Dry run: rm " + pack_dir(iid[7:])}
            shutil.rmtree(pack_dir(iid[7:]), ignore_errors=True)
        return hub(s)
    key, title = game["key"], game.get("title") or game["key"]
    g, out = dict(s["games"].get(key, {})), {}
    st = status(g)
    if op == "press" and iid == "restart":
        return {"restart_steam": True}
    if "at" in job(key) or op not in ("set", "press"):
        pass
    elif g.get("dir") and playing(g.get("exe", "")):
        out["toast"] = t("Close the game first", "Сначала закройте игру")
    elif op == "press" and iid == "remove" and st:
        if DRY:
            return {"toast": "Dry run: " + g["dir"]}
        clear(g)
        for k in ("dir", "proxy", "version"):
            g.pop(k, None)
        s["games"][key] = g
        save(s)
        out.update(launch=launch_of(key, g), toast=t("Removed", "Убрано"))
    elif (op == "press" and iid == "install") or (op == "set" and iid in ("frames", "as", "upscaler", "fps", "exe")):
        g["title"] = title
        g.setdefault("kind", "opti")
        if iid == "frames":
            g["kind"] = val if val in ("anr", "helix") else "opti"
        elif op == "set":
            g[iid] = val
        if op == "set" and st and iid in ("upscaler", "fps"):
            p = os.path.join(g["dir"], INI)
            if st == "ok":
                write(p, set_ini(read(p), settings(g)))
        if iid == "install" or (st and iid in ("frames", "as")):
            c = looked(s, key, top(game.get("install_dir") or ""))
            if c["cheat"] or not c["exes"]:
                return game_page(s, key, title, game)
            g["exe"] = g.get("exe") if g.get("exe") in c["exes"] else c["exes"][0]
            if playing(g["exe"]):
                out["toast"] = t("Close the game first", "Сначала закройте игру")
            elif DRY:
                return {"toast": "Dry run: " + os.path.dirname(g["exe"])}
            else:
                start(key, {**g, "dir": os.path.dirname(g["exe"])})
        else:
            s["games"][key] = g
            save(s)
    # The start follows what is in the folder (put there by the process above).
    g = load()["games"].get(key, {})
    if "launch" not in out and "added" in game and "at" not in job(key):
        want, now = launch_of(key, g), game.get("added") or {}
        if (now.get("env") or {}) != want.get("env", {}):
            out["launch"] = want
    out.update(game_page(load(), key, title, game))
    return out


if __name__ == "__main__":
    if sys.argv[1:2] == ["--install"]:
        RU = sys.argv[3:] == ["ru"]
        install(sys.argv[2], json.loads(sys.stdin.read()))
    else:
        ask = json.loads(sys.stdin.readline() or "{}")
        RU = ask.get("lang", os.environ.get("LENTA_LANG")) == "ru"
        print(json.dumps(answer(ask), ensure_ascii=False))
