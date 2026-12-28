"""Keep SDL's window and storage options in sync with the regular Android app."""
import sys
from copy import deepcopy
import xml.etree.ElementTree as ET

ns = "http://schemas.android.com/apk/res/android"
ET.register_namespace("android", ns)
android = "{" + ns + "}"
tree = ET.parse(sys.argv[1])
root = tree.getroot()


def add(parent, tag, **attrs):
    return ET.SubElement(parent, tag, {android + k: v for k, v in attrs.items()})


app = root.find("application")
root.remove(app)
add(root, "uses-feature", name="android.hardware.vr.headtracking", version="1", required="true")
add(root, "uses-permission", name="org.khronos.openxr.permission.OPENXR_SYSTEM")
add(root, "uses-permission", name="android.permission.REQUEST_INSTALL_PACKAGES")
queries = root.find("queries")
add(queries, "provider", authorities="org.khronos.openxr.runtime_broker;org.khronos.openxr.system_runtime_broker")
add(ET.SubElement(queries, "intent"), "action", name="org.khronos.openxr.OpenXRRuntimeService")
root.append(app)
add(app, "meta-data", name="com.oculus.supportedDevices", value="quest2|quest3|quest3s")
flat = app.find("activity")
flat.remove(flat.find("intent-filter"))
flat.set(android + "screenOrientation", "landscape")
vr = deepcopy(flat)
vr.set(android + "name", ".QuestRace")
vr.set(android + "process", ":vr")
vr.set(android + "taskAffinity", root.get("package") + ".vr")
app.append(vr)
# The SDL setup panel can import files but can never start a flat game.
flat.set(android + "name", ".QuestInstall")
flat.set(android + "exported", "false")
flat.set(android + "process", ":setup")
flat.set(android + "launchMode", "standard")
add(app, "receiver", name=".AppUpdate$InstallResult", exported="false", process=":home")
home = add(app, "activity", name=".QuestHome", exported="true", process=":home",
           screenOrientation="landscape", launchMode="singleTop",
           theme="@android:style/Theme.Material.NoActionBar.Fullscreen")


def launcher(activity, *categories):
    intent = ET.SubElement(activity, "intent-filter")
    add(intent, "action", name="android.intent.action.MAIN")
    for suffix in ("android.intent.category.DEFAULT", *categories):
        add(intent, "category", name=suffix)


launcher(home, "android.intent.category.LAUNCHER", "com.oculus.intent.category.2D",
         "com.oculus.intent.category.VR_HOME_LAUNCHER")
launcher(vr, "com.oculus.intent.category.VR")
ET.indent(tree)
tree.write(sys.argv[1], encoding="utf-8", xml_declaration=True)
