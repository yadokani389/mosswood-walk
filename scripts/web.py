import gzip
import json
import os
import shutil
import struct
import subprocess
import sys
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

LIMIT = 25 * 1024**2


def texture(image, data):
    name = image["name"]
    if name.endswith("_4k"):
        size = 2048
    elif name.endswith(("_rough_2k", "_arm_2k")) or name.startswith("dry_river_pebbles"):
        size = 1024
    else:
        return data
    fmt = image["mimeType"].split("/")[1] + ":-"
    return subprocess.run(
        ["magick", "-limit", "thread", "2", fmt, "-resize", str(size),
         "-strip", "-sampling-factor", "4:4:4", "-quality", "92", fmt],
        input=data, stdout=subprocess.PIPE, check=True,
    ).stdout


def split(source, out, *, optimize=False):
    with source.open("rb") as f:
        magic, version, size, length, kind = struct.unpack("<4sIII4s", f.read(20))
        assert (magic, version, size, kind) == (b"glTF", 2, source.stat().st_size, b"JSON")
        scene = json.loads(f.read(length))
        length, kind = struct.unpack("<I4s", f.read(8))
        assert kind == b"BIN\0" and len(scene["buffers"]) == 1
        start = f.tell()
        assert length + start == size
        images = {i["bufferView"]: i for i in scene["images"]}
        buffers = scene["buffers"] = []
        views = scene["bufferViews"]
        for prefix in ("mesh", "texture"):
            shard = None
            for index, view in enumerate(views):
                if (index in images) != (prefix == "texture"):
                    continue
                n = view["byteLength"]
                assert view["buffer"] == 0 and n <= LIMIT
                f.seek(start + view.get("byteOffset", 0))
                data = f.read(n)
                assert len(data) == n
                if optimize and index in images:
                    data = texture(images[index], data)
                    view["byteLength"] = n = len(data)
                if shard is None or shard.tell() + n > LIMIT:
                    if shard:
                        shard.close()
                    name = f"{prefix}-{len(buffers):02}.bin"
                    buffers.append({"uri": name})
                    shard = (out / name).open("wb")
                view.update(buffer=len(buffers) - 1, byteOffset=shard.tell())
                shard.write(data)
                shard.write(bytes(-n % 4))
                buffers[-1]["byteLength"] = shard.tell()
            if shard:
                shard.close()
    (out / "forest.gltf").write_text(json.dumps(scene, separators=(",", ":")))


def build(wasm, out):
    out.mkdir(parents=True, exist_ok=False)
    assets = out / "assets"
    assets.mkdir()
    split(Path("assets/forest.glb"), assets, optimize=True)
    shutil.copyfile("web/index.html", out / "index.html")
    shutil.copyfile("web/_headers", out / "_headers")
    subprocess.run(
        ["wasm-bindgen", "--target", "web", "--no-typescript",
         "--out-name", "forest", "--out-dir", out, wasm],
        env={**os.environ, "RAYON_NUM_THREADS": "2"},
        check=True,
    )
    binary = out / "forest_bg.wasm"
    if binary.stat().st_size > LIMIT:
        subprocess.run(
            ["wasm-opt", "--enable-bulk-memory", "--enable-sign-ext",
             "--enable-reference-types", "--enable-multivalue",
             "--enable-nontrapping-float-to-int", "-O1", binary, "-o", binary],
            env={**os.environ, "BINARYEN_CORES": "2"},
            check=True,
        )
    packed = out / "forest-wasm.bin"
    packed.write_bytes(gzip.compress(binary.read_bytes(), compresslevel=6, mtime=0))
    binary.unlink()
    files = [p for p in out.rglob("*") if p.is_file()]
    for path in files:
        if path.stat().st_size > LIMIT:
            raise ValueError(f"{path} exceeds 25 MiB")
    print(len(files), "files,", sum(p.stat().st_size for p in files), "bytes")


class LocalFiles(SimpleHTTPRequestHandler):
    def send_head(self):
        del self.headers["If-Modified-Since"]
        del self.headers["If-None-Match"]
        return super().send_head()

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        super().end_headers()


def serve(directory, port="18743"):
    os.chdir(directory)
    with ThreadingHTTPServer(("127.0.0.1", int(port)), LocalFiles) as server:
        print(f"Serving http://127.0.0.1:{server.server_port}/", flush=True)
        server.serve_forever()


if __name__ == "__main__":
    if sys.argv[1] == "serve":
        serve(*sys.argv[2:])
    else:
        build(sys.argv[1], Path(sys.argv[2]))
