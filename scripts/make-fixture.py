#!/usr/bin/env python3
"""Build the demonstration .figcraft file with the installed FigCraft CLI."""
import argparse
import base64
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import zlib


def command(name, /, **params):
    return {"command": name, "params": params}


def layer(kind, name, /, *dimensions, **props):
    width, height = dimensions or (None, None)
    children = props.pop("children", None)
    return {key: value for key, value in {
        "type": kind, "name": name, "width": width, "height": height,
        "children": children, "props": props,
    }.items() if value is not None}


def text(name, value, size=16, **props):
    return {
        **layer("text", name, fill="#183044", fontSize=size, **props),
        "text": value,
    }


def mapped(name, control, style="native", label=None, **props):
    semantic = {"control": control, "style": style}
    if label is not None:
        semantic["label"] = label
    return layer("component", name, 224, 46, pluginData={
        "fig2slint.mapping": json.dumps(semantic),
    }, **props)


def landscape():
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = []
    for y in range(72):
        row = bytearray([0])
        for x in range(128):
            if y > 49 - abs(x - 82) * 0.38 or y > 57 - abs(x - 42) * 0.55:
                row.extend((29, 89 + y, 104))
            else:
                row.extend((99 + x, 161 + y, 209 + y // 2))
        rows.append(row)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 128, 72, 8, 2, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b"")
    return base64.b64encode(png).decode()


PANEL = dict(layout="vertical", padding=20, gap=12, fill="#FFFFFF", cornerRadius=14)


def screen_layers():
    dashboard = layer("frame", "Dashboard", 880, 600, children=[
        layer("frame", "Header", 832, 68, children=[
            text("Screen title", "Operations dashboard", 28, fontWeight=700, sizingH="fill"),
            {**layer("vector", "Signal icon", 24, 24, fill="#276473"), "path": "M0 15 L6 9 L12 15 L24 0 L24 9 L12 24 Z"},
        ], layout="horizontal", padding=12, gap=12, crossAlign="center", sizingH="fill", fill="#BDDEE4", cornerRadius=10),
        layer("frame", "Summary", 832, 112, children=[], layout="horizontal", gap=14, sizingH="fill", fill="none"),
        layer("frame", "Feature", 832, 204, children=[
            layer("rectangle", "Cover", 256, 144, fill="none", cornerRadius=10, clip=True),
            layer("frame", "Feature copy", 480, 151, children=[
                text("Feature title", "Regional activity", 21, fontWeight=600, sizingH="fill"),
                text("Feature summary", "Compare active projects across locations.\nIncludes \"quoted\" terms, Unicode ✓ and a literal \\(escape).", 14, sizingH="fill"),
            ], layout="vertical", gap=8, sizingH="fill", fill="none"),
        ], layout="horizontal", gap=16, padding=16, sizingH="fill", fill="#FFFFFF", cornerRadius=12),
    ], layout="vertical", gap=16, padding=24, fill="#F4FAFB")

    settings = layer("frame", "Settings", 740, 480, children=[
        text("Settings title", "Workspace settings", 27, fontWeight=700, sizingH="fill"),
        layer("frame", "Preferences", 680, 128, layout="grid", gridColumns=2, gridRows=2, rowGap=8, columnGap=16, sizingH="fill",
            children=[text("Name label", "Notifications", gridColumn=0, gridRow=0),
                      text("Theme label", "Theme", gridColumn=0, gridRow=1)], fill="none"),
        layer("ellipse", "Status dot", 16, 16, fill="#38956B"),
        layer("rectangle", "Status swatch", 66, 22, stroke="#276473", strokeWeight=1, strokeAlign="inside", fill="#BDEFF4", cornerRadius=[4, 8, 4, 8]),
    ], **PANEL)

    login = layer("frame", "Login", 540, 460, children=[
        text("Title", "Sign in", 30, fontWeight=700, sizingH="fill"),
        text("Instructions", "Use your workspace account.", sizingH="fill"),
    ], layout="vertical", gap=16, padding=28, fill="#F4FAFB")

    return [dashboard, settings, login]


def library_layers():
    nav_action = layer(
        "component", "Primary action", 170, 43,
        children=[text("Action label", "Open report", 14, fontWeight=600)],
        layout="horizontal", padding=12, crossAlign="center", fill="#BDEFF4", cornerRadius=8,
        pluginData={"fig2slint.mapping": '{"control":"button","style":"custom"}'},
    )
    card = layer("component", "Metric card", 220, 108, children=[
        text("Metric", "42", 30, fontWeight=700),
        text("Metric label", "Active projects", 14),
        text("Caption", "Updated today", 12),
    ], **PANEL)
    specs = [
        ("Email field", "text-input", "Email"), ("Password field", "password-input", "Password"),
        ("Remember me", "checkbox", "Remember me"), ("Notifications switch", "switch", "Notifications"),
        ("Theme picker", "dropdown", "Theme"), ("Volume", "slider", "Volume"),
        ("Progress", "progress", None), ("Radio option", "radio", "Option A"),
        ("List model", "list", None), ("Table model", "table", None),
        ("Help label", "label", "Help"), ("Navigation link", "navigation", "Continue"),
        ("Help overlay", "tooltip", None), ("Confirmation panel", "dialog", None), ("Status card", "card", None),
    ]
    catalog = [
        mapped(name, control, "custom" if control == "radio" else "native", label,
               fill="#E9F5F6", cornerRadius=6)
        for name, control, label in specs
    ]
    tabs = mapped("Example tabs", "tabs", fill="#E9F5F6")
    tabs.update(width=400, height=160, children=[
        layer("frame", "General", 300, 80, children=[text("General label", "General preferences")]),
        layer("frame", "Advanced", 300, 80, children=[text("Advanced label", "Advanced preferences")]),
    ])
    return [nav_action, card, *catalog, tabs]


class FixtureBuilder:
    def __init__(self, cli, work):
        self.cli = cli
        self.work = work

    def run(self, steps, output, source=None):
        script = self.work / "commands.json"
        script.write_text(json.dumps(steps))
        args = [self.cli, "run", "--no-system-fonts", str(script), "--out", str(output)]
        if source is not None:
            args += ["--in", str(source)]
        result = subprocess.run(args, capture_output=True, text=True, check=True)
        return [json.loads(line)["result"] for line in result.stdout.splitlines()]


    def add_screens(self):
        source = self.work / "base.figcraft"
        self.run([command("file.rename", name="Operations workspace"),
                        command("page.rename", name="Application"),
                        *[command("node.create", **v) for v in screen_layers()],
                        command("page.add", name="Library")], source)
        return source

    def add_library(self, source):
        layers = library_layers()
        names = [node["name"] for node in layers]
        library = self.work / "library.figcraft"
        # Arrange originals in a library grid so designers can inspect them.
        results = self.run([command("node.create", **v, x=(index % 4) * 270, y=(index // 4) * 146)
                                 for index, v in enumerate(layers)], library, source)
        ids = {name: row["id"] for name, row in zip(names, results)}
        children = {name: row.get("children", []) for name, row in zip(names, results)}
        return library, ids, children

    def find_layers(self, library):
        steps = [
            command("page.select", index=0),
            command("node.find", name="Dashboard"),
            command("node.find", name="Settings", type="frame"),
            command("node.find", name="Login"),
            command("node.find", name="Summary"),
            command("node.find", name="Preferences"),
            command("node.find", name="Cover"),
        ]
        query = self.work / "query.figcraft"
        _, *found = self.run( steps, query, library)
        return query, [row["ids"][0] for row in found]

    def add_instances(self, library_data, design_data):
        _, ids, children = library_data
        query, (dashboard_id, _, login_id, summary_id, grid_id, cover_id) = design_data
        themed = self.work / "themed.figcraft"
        results = self.run([
            command("variable.createCollection", name="Palette", modes=["Light", "Dark"]),
            command("variable.create", collection="Palette", name="surface", type="color", values={"Light":"#F4FAFB","Dark":"#22323E"}),
            command("variable.create", collection="Palette", name="screen-background", type="color", value={"alias":"surface"}),
            command("variable.bind", ids=[dashboard_id, login_id], field="fill", variable="screen-background"),
            command("variable.createCollection", name="Sizing", modes=["Default"]),
            command("variable.create", collection="Sizing", name="screen-padding", type="number", value=24),
            command("variable.bind", ids=[dashboard_id], field="paddingTop", variable="screen-padding"),
            command("component.addProperty", id=ids["Primary action"], name="Label", type="text", layer=children["Primary action"][0]["id"]),
            command("component.addProperty", id=ids["Metric card"], name="Amount", type="text", layer=children["Metric card"][0]["id"]),
            command("component.addProperty", id=ids["Metric card"], name="Show caption", type="boolean", layer=children["Metric card"][2]["id"]),
            command("image.place", target=cover_id, data=landscape(), mode="fit"),
            command("instance.create", component=ids["Primary action"], parent=dashboard_id),
            command("instance.create", component=ids["Primary action"], parent=login_id),
            command("instance.create", component=ids["Metric card"], parent=summary_id),
            command("instance.create", component=ids["Metric card"], parent=summary_id),
            command("instance.create", component=ids["Email field"], parent=login_id),
            command("instance.create", component=ids["Password field"], parent=login_id),
            command("instance.create", component=ids["Remember me"], parent=login_id),
            command("instance.create", component=ids["Notifications switch"], parent=grid_id),
            command("instance.create", component=ids["Theme picker"], parent=grid_id),
        ], themed, query)
        return themed, grid_id, results[-9:]

    def finish(self, output, instance_data):
        themed, grid_id, results = instance_data
        action, sign_in, metric_one, metric_two, email, password, remember, switch, picker = (r["id"] for r in results[-9:])
        self.run([
            command("instance.setProperties", ids=[action], properties={"Label":"Open report"}),
            command("instance.setProperties", ids=[sign_in], properties={"Label":"Sign in"}),
            command("instance.setProperties", ids=[metric_one], properties={"Amount":"42"}),
            command("instance.setProperties", ids=[metric_two], properties={"Amount":"108", "Show caption":False}),
            command("node.reorder", id=sign_in, index=4),
            command("node.set", ids=[email, password], props={"sizingH":"fill"}),
            command("node.set", ids=[switch], props={"gridColumn":1,"gridRow":0}),
            command("node.set", ids=[picker], props={"gridColumn":1,"gridRow":1}),
        ], output, themed)


    def build(self, output):
        library = self.add_library(self.add_screens())
        layers = self.find_layers(library[0])
        self.finish(output, self.add_instances(library, layers))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--figcraft-cli", default=os.environ.get("FIGCRAFT_CLI", "/Applications/FigCraft.app/Contents/MacOS/figcraft-cli"))
    parser.add_argument("output", type=Path)
    options = parser.parse_args()
    if options.output.exists():
        parser.error("output already exists")
    with tempfile.TemporaryDirectory() as temp:
        try:
            FixtureBuilder(options.figcraft_cli, Path(temp)).build(options.output.resolve())
        except subprocess.CalledProcessError as error:
            raise SystemExit(error.stderr + error.stdout)
