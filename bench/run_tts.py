import sys,time,json,glob,os,numpy as np,soundfile as sf,librosa
eng=sys.argv[1]; H=os.path.expanduser('~/.cache/huggingface/hub/'); snap=lambda p:sorted(glob.glob(H+p+'/snapshots/*'))[-1]
T=json.load(open('data/tts_texts.json')); thr=int(os.environ.get('THR','6'))
t=time.time()
if eng.startswith('zero'):
    from zerotts import ZeroTTS
    m=ZeroTTS.from_pretrained('zeroweight-ai/ZeroTTS') if eng=='zero-fp32' else ZeroTTS(os.environ['ZDIR'],intra_op_num_threads=thr)
    if eng=='zero-fp32': m=ZeroTTS(snap('models--zeroweight-ai--ZeroTTS'),intra_op_num_threads=thr)
    sr=m.sample_rate; go=lambda x:m.synthesize_stream(x,voice=os.environ.get('VOICE','maichi'))
else:
    from vieneu import Vieneu
    k={'turbo-cpu':dict(device='cpu',backend='onnx',threads=thr),'turbo-int8':dict(device='cpu',backend='onnx',precision='int8',threads=thr),'turbo-gpu':dict(device='cuda',backend='pytorch'),'nano-cpu':dict(mode='v3nano',threads=thr)}[eng]
    m=Vieneu(**k); sr=m.sample_rate; go=m.infer_stream
load=time.time()-t; list(go(T[0]['text'])); rows=[]; os.makedirs(f'out/tts/{eng}',exist_ok=True)
for i,x in enumerate(T):
    t=time.perf_counter(); f=None; a=[]
    for c in go(x['text']):
        if f is None: f=1000*(time.perf_counter()-t)
        a.append(np.asarray(c,dtype='float32').ravel())
    tot=time.perf_counter()-t; a=np.concatenate(a); p=os.path.abspath(f'out/tts/{eng}/{i}.wav')
    sf.write(p.replace('.wav','.hq.wav'),a,sr); sf.write(p,librosa.resample(a,orig_sr=sr,target_sr=16000),16000,subtype='PCM_16')
    rows.append(dict(ref=x['norm'],wav=p,ttfa=f,rtf=tot/(len(a)/sr),dur=len(a)/sr))
json.dump(rows,open(f'data/tts-{eng}.json','w'),ensure_ascii=False)
q=lambda k,p:sorted(r[k] for r in rows)[int(len(rows)*p)]
print(eng,f"load {load:.1f}s TTFA p50 {q('ttfa',.5):.0f} p95 {q('ttfa',.95):.0f} ms | RTF p50 {q('rtf',.5):.2f} p95 {q('rtf',.95):.2f} | audio {sum(r['dur'] for r in rows):.0f}s",flush=True)
