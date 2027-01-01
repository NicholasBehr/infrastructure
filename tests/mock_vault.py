"""Synthetic vault with deterministic failure injection."""
import os
from pathlib import Path
import sys


def install():
    fake = Path("op")
    fake.write_text("#!" + sys.executable + "\n" + """
import sys, json
from pathlib import Path
args = sys.argv
if args[1:] == ['vault', 'get', 'Infrastructure Test', '--format=json']:
    print(json.dumps(dict(id='v'*26, name='Infrastructure Test')))
    sys.exit(0)
if args[1]=='read':
    obj=json.loads(Path("vault.json").read_text())
    field=args[2].split('/')[-1]
    assert field in ("public key","hostname","username","port")
    assert args[2]=="op://"+"v"*26+"/"+obj["id"]+"/"+field
    print("invalid" if Path("bad").exists() else obj[field])
    sys.exit(0)
assert args[1] == 'item' and args[-3:] == ['--vault', 'v'*26, '--format=json']
p = Path('vault.json')
extra = Path('vault-second.json')
if args[2] == 'list':
    rows = [json.loads(p.read_text())] if p.exists() else []
    if extra.exists():
        rows.append(json.loads(extra.read_text()))
    print(json.dumps(rows * (2 if Path('duplicate').exists() else 1)))
elif args[2] == 'create':
    if args[3:8]==['--category','ssh','--ssh-generate-key=ed25519','--title','infrastructure-admin-signer-v1']:
        obj={'title':args[7],'public key':Path("signer.pub").read_text()}
    elif args[3]=='--category':
        assert args[4:8]==['ssh','--ssh-generate-key=ed25519','--title','infrastructure-storage-box-v1']
        assert args[8].startswith('hostname[text]=')
        obj={'title':args[7],'public key':Path("storage.pub").read_text()}
        for arg in args[8:-3]:
            name,value=arg.split('[text]=')
            obj[name]=value
    else:
        assert args[3] == '-'
        obj = json.load(sys.stdin)
    obj.update(id=('c' if Path('ack').exists() else 'a')*26, vault=dict(id='v'*26))
    if Path('multi').exists() and p.exists():
        p = extra
        obj['id']='d'*26
    with p.open('x') as f:
        json.dump(obj, f)
    if not Path('ack').exists():
        sys.exit(1)
    print(json.dumps(obj))
elif args[2]=='edit':
    obj=json.loads(p.read_text())
    assert args[3]==obj["id"] and obj["hostname"]==obj["username"]=="pending"
    for arg in args[4:-3]:
        name,value=arg.split('=')
        assert name in ("hostname","username")
        obj[name]=value
    p.write_text(json.dumps(obj))
    if Path("lost-edit").exists():
        sys.exit(1)
elif args[2] == 'get':
    if args[3]=='d'*26 and Path('multi').exists():
        p=extra
    else:
        assert args[3] == ('c' if Path('ack').exists() else 'a')*26
    obj = json.loads(p.read_text())
    if Path('bad').exists():
        obj['fields'][0]['value'] = '{}'
    print(json.dumps(obj))
else:
    sys.exit(2)
""")
    fake.chmod(0o700)
    os.environ["PATH"] = str(Path.cwd()) + ":" + os.environ["PATH"]
