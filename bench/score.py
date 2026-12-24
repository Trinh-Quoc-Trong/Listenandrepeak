"""Chấm WER và tỷ lệ từ tiếng Anh nhận đúng. Dùng: score.py out/<model>__<set>.json ..."""
import re,json,sys,unicodedata,os
from collections import Counter
import jiwer
from num2words import num2words
TONE={'òa':'oà','óa':'oá','ỏa':'oả','õa':'oã','ọa':'oạ','òe':'oè','óe':'oé','ỏe':'oẻ','õe':'oẽ','ọe':'oẹ','ùy':'uỳ','úy':'uý','ủy':'uỷ','ũy':'uỹ','ụy':'uỵ'}
INI='ngh|ng|nh|gh|gi|kh|ph|th|tr|ch|qu|b|c|d|đ|g|h|k|l|m|n|p|r|s|t|v|x|'
RHY='a|ac|ach|ai|am|an|ang|anh|ao|ap|at|au|ay|e|ec|em|en|eng|eo|ep|et|i|ia|ich|iec|iem|ien|ieng|iep|iet|ieu|im|in|inh|ip|it|iu|o|oa|oac|oach|oai|oam|oan|oang|oanh|oat|oay|oc|oe|oen|oeo|oet|oi|om|on|ong|op|ot|u|ua|uan|uang|uat|uay|uc|ue|uech|uenh|ui|um|un|ung|uoc|uoi|uom|uon|uong|uop|uot|uou|up|ut|uu|uy|uya|uych|uyen|uyet|uynh|uyt|uyu|y|yem|yen|yet|yeu'
SYL=re.compile(f'^({INI})({RHY})$')
def base(w): return ''.join(c for c in unicodedata.normalize('NFD',w.replace('đ','d')) if not unicodedata.combining(c))
def isvi(w): return bool(SYL.match(base(w)))
def norm(t,lang):
    t=unicodedata.normalize('NFC',t).lower()
    if lang=='vi':
        t=re.sub(r'(?<=\d)\.(?=\d{3}\b)','',t); t=re.sub(r'(\d),(\d)',r'\1 phẩy \2',t); t=t.replace('%',' phần trăm ')
    else: t=re.sub(r'(?<=\d),(?=\d{3})','',t); t=t.replace('%',' percent ')
    t=re.sub(r'(\d+)',lambda m:' '+num2words(int(m[1]),lang=lang)+' ' if len(m[1])<13 else m[1],t)
    t=t.replace("'",'' if lang=='en' else ' '); t=re.sub(r'[^\w\s]|_',' ',t)
    if lang=='vi':
        t=t.replace('lẻ','linh').replace('ngàn','nghìn')
        t=' '.join(re.sub('|'.join(TONE),lambda m:TONE[m[0]],w) if not w.startswith('qu') else w for w in t.split())
    return ' '.join(t.split())
def score(rows,s):
    L='en' if s=='en' else 'vi'; R=[norm(r['ref'],L) for r in rows]; Y=[norm(r['hyp'],L) for r in rows]
    w=jiwer.wer(R,Y); tot=hit=0
    if L=='vi':
        for a,b in zip(R,Y):
            ca=Counter(x for x in a.split() if x.isalpha() and not isvi(x)); cb=Counter(b.split()); tot+=sum(ca.values()); hit+=sum(min(v,cb[k]) for k,v in ca.items())
    # so khớp bỏ khoảng trắng: "docker file" và "dockerfile" coi là giống nhau
    cer=jiwer.cer([a.replace(' ','') for a in R],[b.replace(' ','') for b in Y])
    t=sorted(r['ms'] for r in rows if r.get('ms')); 
    return dict(wer=round(100*w,2),cer=round(100*cer,2),en_recall=round(100*hit/tot,1) if tot else None,p50=round(t[len(t)//2]) if t else None,p95=round(t[int(len(t)*.95)]) if t else None,n=len(rows))
if __name__=='__main__':
    for f in sorted(sys.argv[1:]):
        m,s=os.path.basename(f)[:-5].rsplit('__',1); print(f'{m:34s} {s:10s}',score(json.load(open(f)),s))
