// Local authoring. Production clients independently verify the signed envelope and every asset.
import assert from 'node:assert/strict';
import {createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign} from 'node:crypto';
import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const domain=Buffer.from('PlaySpaceLiveDesign/v1\n');
const themes=['classic','winter','new-year','christmas','spring','summer','autumn','halloween','easter','space','anniversary'];
const maxAsset=2*1024*1024;
const maxPackage=12*1024*1024;

function assetName(name){
  assert(typeof name==='string'&&/^[a-z0-9][a-z0-9-]{0,63}\.webp$/.test(name)&&
    !/^(?:con|prn|aux|nul|com[1-9]|lpt[1-9])\./.test(name),'Expected a safe WebP filename');
  return name;
}
function json(file){
  return JSON.parse(fs.readFileSync(file,'utf8').replace(/^\uFEFF/,''));
}
function put(file,data){
  fs.mkdirSync(path.dirname(file),{recursive:true});
  fs.writeFileSync(file,typeof data==='string'||Buffer.isBuffer(data)?data:JSON.stringify(data,null,2)+'\n');
}
function envelope(manifest,privateKey,keyId){
  const payload=Buffer.from(JSON.stringify(manifest));
  const signature=sign('sha256',Buffer.concat([domain,payload]),privateKey);
  return {keyId,payload:payload.toString('base64'),signature:signature.toString('base64')};
}
function draft(theme){
  assert(themes.includes(theme),'Unknown theme ID');
  return {schemaVersion:1,channel:'stable',revision:1,publishedAt:new Date().toISOString(),
    minClient:'2.4.0',maxClient:null,requires:['atmosphere-v1'],
    changelog:{ru:'Первое оформление',en:'Initial appearance'},
    themes:[{id:theme,version:1}],calendar:[]};
}
function build(manifest,source,out,privateKey,keyId){
  assert(Number.isSafeInteger(manifest.revision)&&manifest.revision>0&&manifest.revision<=1_000_000_000,'Invalid revision');
  assert(Array.isArray(manifest.themes)&&manifest.themes.length<=themes.length&&
    manifest.themes.every(theme=>themes.includes(theme.id)),'Invalid themes');
  const files=[...new Set(manifest.themes.flatMap(theme=>[theme.background,theme.banner,theme.decoration]).filter(Boolean))].map(assetName);
  assert(files.length<=24,'Too many image files');
  const objects=[];
  let total=0;
  for(const file of files){
    const from=path.join(source,file);
    const stat=fs.lstatSync(from);
    assert(stat.isFile()&&stat.size>=1&&stat.size<=maxAsset,'Visual asset exceeds the size limit');
    const data=fs.readFileSync(from);
    assert.equal(data.subarray(0,4).toString(),'RIFF','Expected a WebP image');
    assert.equal(data.subarray(8,12).toString(),'WEBP','Expected a WebP image');
    total+=data.length;
    assert(total<=maxPackage,'Visual package exceeds the size limit');
    objects.push({metadata:{file,size:data.length,sha256:createHash('sha256').update(data).digest('hex')},data});
  }
  const signedManifest=envelope({...manifest,assets:objects.map(item=>item.metadata)},privateKey,keyId);
  for(const {data,metadata} of objects)put(path.join(out,'revisions',String(manifest.revision),'assets',metadata.file),data);
  put(path.join(out,'manifest.json'),signedManifest);
}
function nativeVerify(exe,out,pub,keyId){
  execFileSync(path.resolve(exe),['--verify-live-design',path.resolve(out),path.resolve(pub),keyId],
    {stdio:'inherit',windowsHide:true});
}

const [command,...args]=process.argv.slice(2);
switch(command){
  case 'new': {
    const [theme,filename]=args;
    assert(theme&&filename,'new <theme ID> <draft.json>');
    assert(!fs.existsSync(filename),'Draft already exists');
    put(filename,draft(theme));
    break;
  }
  case 'optimize': {
    const [source,target,quality='79']=args;
    assert(source&&target,'optimize <input image> <output.webp> [quality]');
    assert(/^(?:[4-8][0-9]|90)$/.test(quality)&&target.endsWith('.webp'),'Choose a WebP file and quality 40–90');
    assert(!fs.existsSync(target),'Destination already exists');
    fs.mkdirSync(path.dirname(target),{recursive:true});
    const program='from PIL import Image,ImageOps\nimport sys\nwith Image.open(sys.argv[1]) as source:\n image=ImageOps.exif_transpose(source)\n image.thumbnail((2560,1600),Image.Resampling.LANCZOS)\n image.save(sys.argv[2],"WEBP",quality=int(sys.argv[3]),method=6)\n';
    execFileSync(process.env.PLAYSPACE_IMAGE_PYTHON??'python',['-c',program,source,target,quality],{stdio:'inherit',windowsHide:true});
    break;
  }
  case 'build': {
    const [config,source,out,exe,keyId='primary-1']=args;
    const secret=process.env.PLAYSPACE_DESIGN_PRIVATE_KEY_FILE;
    assert(config&&source&&out&&exe&&secret,'build <draft.json> <asset directory> <new output directory> <PlaySpace exe> [key ID]');
    assert(['primary-1','secondary-1'].includes(keyId),'Unknown production key slot');
    assert(!fs.existsSync(out),'Output directory already exists');
    const privateKey=createPrivateKey({key:fs.readFileSync(secret),passphrase:process.env.PLAYSPACE_DESIGN_PRIVATE_KEY_PASSWORD});
    const encoded=createPublicKey(privateKey).export({format:'der',type:'spki'}).toString('base64');
    put(path.join(out,'design-public-key.txt'),encoded+'\n');
    build(json(config),source,out,privateKey,keyId);
    nativeVerify(exe,out,path.join(out,'design-public-key.txt'),keyId);
    break;
  }
  case 'verify': {
    const [out,exe,keyId='primary-1']=args;
    assert(out&&exe,'verify <package directory> <PlaySpace exe> [key ID]');
    nativeVerify(exe,out,path.join(out,'design-public-key.txt'),keyId);
    break;
  }
  case 'archive': {
    const [out,exe,archive,keyId='primary-1']=args;
    assert(out&&exe&&archive?.endsWith('.zip'),'archive <package directory> <PlaySpace exe> <archive.zip> [key ID]');
    assert(!fs.existsSync(archive),'Archive already exists');
    nativeVerify(exe,out,path.join(out,'design-public-key.txt'),keyId);
    const verified=json(path.join(out,'manifest.json'));
    const {revision,assets}=JSON.parse(Buffer.from(verified.payload,'base64'));
    assert(Number.isSafeInteger(revision)&&revision>0,'Invalid archive revision');
    const entries=['manifest.json',...assets.map(asset=>'revisions/'+revision+'/assets/'+assetName(asset.file))];
    const command=String.raw`
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=[IO.Compression.ZipFile]::Open($env:PLAYSPACE_DESIGN_ARCHIVE_OUT,[IO.Compression.ZipArchiveMode]::Create)
try {
  foreach ($entry in ($env:PLAYSPACE_DESIGN_ARCHIVE_ENTRIES | ConvertFrom-Json)) {
    $source=[IO.Path]::Combine($env:PLAYSPACE_DESIGN_ARCHIVE_IN,$entry)
    [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$source,$entry) | Out-Null
  }
} finally { $zip.Dispose() }
`;
    execFileSync('powershell.exe',['-NoProfile','-NonInteractive','-EncodedCommand',Buffer.from(command,'utf16le').toString('base64')],{
      env:{...process.env,PLAYSPACE_DESIGN_ARCHIVE_IN:path.resolve(out),
        PLAYSPACE_DESIGN_ARCHIVE_OUT:path.resolve(archive),PLAYSPACE_DESIGN_ARCHIVE_ENTRIES:JSON.stringify(entries)},
      stdio:'inherit',windowsHide:true
    });
    break;
  }
  case 'fixture': {
    const [out,source]=args;
    assert(out&&source,'fixture <new directory> <background.webp>');
    assert(!fs.existsSync(out),'Fixture directory already exists');
    const {privateKey,publicKey}=generateKeyPairSync('rsa',{modulusLength:2048});
    const keyId='test-fixture';
    put(path.join(out,'design-public-key.txt'),publicKey.export({format:'der',type:'spki'}).toString('base64')+'\n');
    put(path.join(out,'source','fixture.webp'),fs.readFileSync(source));
    for(const revision of [1,2,3,4,5]){
      const manifest=draft('new-year');
      manifest.revision=revision;
      manifest.themes[0]={id:'new-year',version:revision,background:'fixture.webp',accent:'#deb4ff',
        headline:{ru:'Зимнее оформление',en:'Winter appearance'},variant:'compact'};
      if(revision===3)manifest.minClient='99.0.0';
      build(manifest,path.join(out,'source'),out,privateKey,keyId);
      const envelopePath=path.join(out,'manifest.json');
      if(revision===4){
        const ver=json(envelopePath);
        ver.signature=Buffer.alloc(256).toString('base64');
        put(envelopePath,ver);
      }
      if(revision===5)put(path.join(out,'revisions','5','assets','fixture.webp'),Buffer.from('Invalid asset bytes'));
      fs.copyFileSync(envelopePath,path.join(out,'manifest-'+revision+'.json'));
    }
    fs.copyFileSync(path.join(out,'manifest-1.json'),path.join(out,'manifest.json'));
    break;
  }
  default:
    console.log('Live Design commands: new · optimize · build · verify · archive · fixture');
    if(command)process.exitCode=2;
}
