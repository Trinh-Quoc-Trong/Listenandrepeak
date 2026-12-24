import glob,os,io,json,random,sys,requests,soundfile as sf,librosa,pandas as pd,numpy as np
H=os.path.expanduser('~/.cache/huggingface/hub'); D='data'; random.seed(42)
man=[]
def add(s,i,wav,sr,t):
    if wav.ndim>1: wav=wav.mean(1)
    if sr!=16000: wav=librosa.resample(wav,orig_sr=sr,target_sr=16000)
    p=f'{D}/{s}/{i}.wav'; os.makedirs(os.path.dirname(p),exist_ok=True); sf.write(p,wav,16000,subtype='PCM_16')
    man.append(dict(set=s,wav=os.path.abspath(p),ref=t,dur=len(wav)/16000))
def pq(glb,s,n,col,mn=1.5):
    fs=glob.glob(f'{H}/{glb}',recursive=True)
    if not fs: print('missing',s); return
    df=pd.concat([pd.read_parquet(f) for f in fs]); df=df.sample(frac=1,random_state=42); k=0
    for i,r in enumerate(df.itertuples()):
        a=getattr(r,'audio'); w,sr=sf.read(io.BytesIO(a['bytes']),dtype='float32')
        if len(w)/sr<mn: continue
        add(s,k,w,sr,getattr(r,col)); k+=1
        if k>=n: break
def server(ds,cfg,split,s,n,col,offs,mx=15):
    k=0
    for o in offs:
        d=requests.get('https://datasets-server.huggingface.co/rows',params=dict(dataset=ds,config=cfg,split=split,offset=o,length=20),timeout=60).json()
        for r in d.get('rows',[]):
            r=r['row']
            b=requests.get(r['audio'][0]['src'],timeout=60).content
            w,sr=sf.read(io.BytesIO(b),dtype='float32')
            if len(w)/sr>mx: continue
            add(s,k,w,sr,r[col]); k+=1
            if k>=n: return
for name in sys.argv[1:]:
    man=[]
    if name=='tech': pq('datasets--g-group-ai-lab--vi-asr-tech-test/**/*.parquet','tech',250,'text')
    if name=='fleurs_vi': pq('datasets--zohuyhieuzo03*/**/fleurs_vi/*.parquet','fleurs_vi',120,'text')
    if name=='cs_med': server('tensorxt/ViMedCSS','default','test','cs_med',120,'segment_text',range(0,1200,140))
    if name=='en': server('openslr/librispeech_asr','clean','test','en',100,'text',range(0,2600,370))
    print(name,len(man),round(sum(m['dur'] for m in man)),'s')
    if man: json.dump(man,open(f'{D}/{name}.json','w'),ensure_ascii=False,indent=0)
