"""Build a local MSI database only, using 64-bit Python 3.11 or 3.12."""
import msilib as m
from msilib import schema, sequence
import uuid
import zipfile


def build(stage, output, version):
    if output.exists() or not m.AMD64:
        raise RuntimeError("Requires a new output file and x64 Python")
    with zipfile.ZipFile(stage/"licenses.zip","x",zipfile.ZIP_DEFLATED) as z:
        for path in sorted((stage/"licenses").rglob("*")):
            if path.is_file():
                z.write(path,path.relative_to(stage))
    db = m.init_database(str(output),schema,"PacketKite",m.gen_uuid(),version,"PacketKite")
    m.add_data(db,"Property",[
        ("ALLUSERS","1"),("INSTALLLEVEL","1"),
        ("UpgradeCode","{A7554687-BD83-42E8-A808-82656091CC00}"),
        ("SecureCustomProperties","OLDVERSION;LATER"),
        ("ARPNOMODIFY","1")])
    m.add_data(db,"Upgrade",[
        ("{A7554687-BD83-42E8-A808-82656091CC00}",None,version,None,512,None,"OLDVERSION"),
        ("{A7554687-BD83-42E8-A808-82656091CC00}",version,None,None,2,None,"LATER")])
    m.add_data(db,"LaunchCondition",[("NOT LATER","A newer PacketKite version is installed.")])
    m.add_data(db,"InstallExecuteSequence",[(action,cond,{"FindRelatedProducts":50,"RemoveExistingProducts":1450}.get(action,index))
        for action,cond,index in sequence.InstallExecuteSequence if action in {
        "FindRelatedProducts","LaunchConditions","CostInitialize","FileCost","CostFinalize",
        "InstallValidate","RemoveExistingProducts","InstallInitialize","ProcessComponents",
        "UnpublishFeatures","RemoveEnvironmentStrings","RemoveFiles","RemoveFolders","InstallFiles",
        "WriteEnvironmentStrings","RegisterUser","RegisterProduct","PublishFeatures",
        "PublishProduct","InstallFinalize"}])
    cab=m.CAB("files.cab")
    root=m.Directory(db,cab,None,str(stage),"TARGETDIR","SourceDir")
    programs=m.Directory(db,cab,root,".","ProgramFiles64Folder",".")
    app=m.Directory(db,cab,programs,".","INSTALLDIR","PACKETKI|PacketKite")
    feature=m.Feature(db,"Client","PacketKite","Desktop application and kite launcher",1)
    for i,path in enumerate(sorted(p for p in stage.iterdir() if p.is_file())):
        component="File"+str(i)
        guid="{"+str(uuid.uuid5(uuid.NAMESPACE_URL,"https://packetkite.dev/msi/"+path.name)).upper()+"}"
        app.start_component(component,feature,0,path.name,guid)
        app.add_file(path.name)
        if path.name=="kite.exe":
            m.add_data(db,"Environment",[("KitePath","=-*PATH","[~];[INSTALLDIR]",component)])
    cab.commit(db)
    db.Commit()
    view=db.OpenView("SELECT FileName FROM File")
    view.Execute(None)
    rows=[]
    while row:=view.Fetch():
        rows.append(row.GetString(1).split("|")[-1])
    if set(rows)!={p.name for p in stage.iterdir() if p.is_file()}:
        raise RuntimeError("Invalid installer file table")
    print("MSI file table checked",sorted(rows))
