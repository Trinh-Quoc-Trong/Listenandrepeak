import sys,json,time,glob,os,soundfile as sf,sherpa_onnx as so
name,pat,threads,sets=sys.argv[1],sys.argv[2],int(sys.argv[3]),sys.argv[4:]
d=glob.glob(os.path.expanduser('~/.cache/huggingface/hub/')+pat)[0]
f=lambda k:[x for x in glob.glob(f'{d}/{k}*.onnx') if ('int8' in x)==(('int8' in name))][0]
tok=glob.glob(f'{d}/tokens.txt') or glob.glob(f'{d}/../../tokens.txt')
r=so.OfflineRecognizer.from_transducer(encoder=f('encoder'),decoder=f('decoder'),joiner=f('joiner'),tokens=tok[0],num_threads=threads,decoding_method='modified_beam_search')
for s in sets:
    out=[]
    for m in json.load(open(f'data/{s}.json')):
        w,sr=sf.read(m['wav'],dtype='float32'); t=time.perf_counter(); st=r.create_stream(); st.accept_waveform(sr,w); r.decode_stream(st)
        out.append({**m,'hyp':st.result.text,'ms':1000*(time.perf_counter()-t)})
    json.dump(out,open(f'out/{name}__{s}.json','w'),ensure_ascii=False,indent=0)
