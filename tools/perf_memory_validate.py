"""Offline validator of independently collected steady-state run and owner-inventory ledgers.

This does not produce, attest or automate Windows measurements. See the driver contract.
"""
import argparse
import itertools
import json
import re
import statistics
import sys
from decimal import Decimal
from fractions import Fraction
from pathlib import Path

from perf_memory_fixture import PINNED_SHA256

MAX_INPUT = 16 * 1024 * 1024
MAX_ROWS = 256


def check(expr, message):
    if not expr:
        raise ValueError(message)


def natural(n, limit=(1 << 64)-1):
    return type(n) is int and 0 <= n <= limit


def token(value, n):
    return isinstance(value,str) and re.fullmatch('[0-9a-f]{' + str(n) + '}', value) is not None


def identity(row):
    return (type(row) is list and len(row)==2 and natural(row[0],(1<<32)-1)
            and row[0]>0 and natural(row[1]) and row[1]>0)


def median(values):
    return statistics.median([Fraction(v) for v in values])


def exact(v):
    if v is None:
        return None
    # All medians of byte counts are dyadic with denominator at most 4, within 28 digits.
    q=Fraction(v)
    return format(Decimal(q.numerator)/Decimal(q.denominator),'f')


def slots():
    for n,kind,temp in itertools.product((5,15,24),('clean','protected'),('cold','warm')):
        for block,order in enumerate(('AB','BA','BA','AB'),1):
            for arm in order:
                yield n,kind,temp,block,arm


def counts(sample, expected, root):
    """Check pre/post birth times and unique independent owner inventory before summing a metric."""
    rows, members = sample['rows'], expected['members']
    if not (type(rows) is list and type(members) is list
            and 0<len(members)<=MAX_ROWS and len(rows)==len(members)):
        return None,None
    if not all(identity(m) for m in members):
        return None,None
    owned={p:b for p,b in members}
    if len(owned)!=len(members) or owned.get(root[0])!=root[1]:
        return None,None
    observed=set()
    for r in rows:
        if not (type(r) is list and len(r)==5 and identity(r[:2])
                and natural(r[2]) and r[2]==r[1] and owned.get(r[0])==r[1]
                and r[0] not in observed):
            return None,None
        observed.add(r[0])
    return tuple(sum(r[i] for r in rows) if all(natural(r[i]) for r in rows) else None
                 for i in (3,4))


def exact_fields(a,b):
    # Python normal equality equates False, 0 and 0.0. Do not coerce evidence.
    return json.dumps(a,sort_keys=True,separators=(',',':'))==json.dumps(b,sort_keys=True,separators=(',',':'))


def evaluate(plan, runs, owner_ledger):
    check(type(plan) is dict and type(plan.get('schema')) is int and plan['schema']==1,'schema')
    check(plan['fixture']==PINNED_SHA256 and token(plan['environment'],64),'fixture/config identity')
    check(plan['scenario'] in ('synthetic','windows-capture'),'capture label')
    check(isinstance(plan['runtime'],str) and re.fullmatch(r'[0-9]{1,5}(\.[0-9]{1,5}){3}',plan['runtime']),
          'runtime version')
    check(type(plan['builds']) is dict and set(plan['builds'])=={'A','B'},'build manifest')
    for b in plan['builds'].values():
        check(token(b['sha256'],64) and token(b['commit'],40) and token(b['tree'],40),'build identity')
    check(type(runs) is list and type(owner_ledger) is list and len(runs)==len(owner_ledger)==96,
          'expected 96 launches and owner ledgers')
    previous_end=-1
    profiles=set(); roots=set(); output=[]; pairs={}
    for (n,kind,temp,block,arm),r,inv in zip(slots(),runs,owner_ledger):
        key=f'{n}/{kind}/{temp}/{block}/{arm}'
        check(r['key']==inv['key']==key,'launch order or independent ledger mismatch: '+key)
        profile,root=r['profile'],r['root']
        check(token(profile,32) and profile not in profiles and profile==inv['profile'],'unique profile: '+key)
        check(identity(root) and tuple(root) not in roots and exact_fields(root,inv['root']),'root identity: '+key)
        check(natural(r['start_ms']) and natural(r['end_ms']) and previous_end<r['start_ms']<r['end_ms'],
              'launches overlap or are reordered: '+key)
        previous_end=r['end_ms'];profiles.add(profile);roots.add(tuple(root))
        check(r['fixture']==plan['fixture'] and r['environment']==plan['environment']
              and r['runtime']==plan['runtime'] and exact_fields(r['build'],plan['builds'][arm]),
              'runtime/build/fixture/config mismatch: '+key)
        check(r['primed'] is (temp=='warm') and exact_fields(r['ready'],list(range(1,n+1))),
              'priming/document readiness: '+key)
        protected=(dict(visible=[1,2], anchor=True, audio_native=True,audio_advances=True,
                        form='Тест № 4 🦊', reloads=0,wrong_sleeps=0)
                   if kind=='protected' else dict(visible=[1]))
        ok=exact_fields(r['controls'],protected)
        samples=r['samples'];expected=inv['samples']
        check(type(samples) is list and type(expected) is list and len(samples)==len(expected)==12,
              'expected 12 steady observations: '+key)
        pvals=[];wvals=[]; last=None
        for i,(s,e) in enumerate(zip(samples,expected)):
            at=s['at']
            # Native polling can be slightly late. Retain actual timestamps; no guessed samples.
            check(natural(at) and natural(e['at']) and e['at']==at and 30000<=at<=r['end_ms']-r['start_ms']
                  and (30000<=at<=30250 if last is None else 4750<=at-last<=5250),
                  'sample outside registered window: '+key)
            last=at
            p,w=counts(s,e,root)
            if p is not None:pvals.append(p)
            if w is not None:wvals.append(w)
        p=median(pvals) if ok and len(pvals)==12 else None
        w=median(wvals) if ok and len(wvals)==12 else None
        output.append(dict(key=key,controls_ok=ok,complete_private_samples=len(pvals),
                           complete_working_set_samples=len(wvals), private_median_bytes=exact(p),
                           working_set_sum_median_bytes=exact(w),
                           private_range_bytes=[str(min(pvals)),str(max(pvals))] if p is not None else None))
        pairs.setdefault((n,kind,temp),{}).setdefault(block,{})[arm]=(p,w)
    cells=[];complete_pairs=0
    for (n,kind,temp),blocks in pairs.items():
        result={}
        for name,i in [('private',0),('working_set_sum',1)]:
            deltas=[arms['B'][i]-arms['A'][i] for arms in blocks.values()
                    if arms['A'][i] is not None and arms['B'][i] is not None]
            result[name+'_paired_delta_bytes']=exact(median(deltas)) if len(deltas)==4 else None
            result[name+'_pair_deltas_bytes']=[exact(arms['B'][i]-arms['A'][i])
                    if arms['A'][i] is not None and arms['B'][i] is not None else None
                    for arms in blocks.values()]
        complete_pairs+=sum(all(x is not None for arm in arms.values() for x in arm) for arms in blocks.values())
        cells.append(dict(tabs=n,workload=kind,cache=temp,**result))
    return dict(stage='steady-state-only',scenario=plan['scenario'],windows_verification=False,
                savings_claim=False,starts=len(runs),complete_pairs=complete_pairs,cells=cells,runs=output)


def unique_object(items):
    obj=dict(items)
    check(len(obj)==len(items),'duplicate JSON key')
    return obj


def load(path):
    with Path(path).open('rb') as f:
        data=f.read(MAX_INPUT+1)
    check(len(data)<=MAX_INPUT,'input exceeds 16 MiB')
    return json.loads(data,object_pairs_hook=unique_object,parse_constant=lambda x:check(False,'nonfinite JSON'))


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    for field in ('plan','runs','inventory'):
        parser.add_argument(field)
    args=parser.parse_args()
    try:
        report=evaluate(load(args.plan),load(args.runs),load(args.inventory))
    except (ValueError,KeyError,TypeError,OSError,IndexError,OverflowError,RecursionError) as exc:
        print('invalid benchmark evidence: '+str(exc),file=sys.stderr)
        return 2
    print(json.dumps(report,ensure_ascii=False,allow_nan=False,indent=2))
    return 0 if report['complete_pairs']==48 else 3


if __name__=='__main__':
    sys.exit(main())
