from pathlib import Path
import json
x=json.loads(Path('work/core-native/data.json').read_text());r=lambda s:json.dumps(s,ensure_ascii=False)
q=['// Generated from the official v1.0.4 Quran reader assets; zero-based inclusive ayah indices.']
for edition in ['hafs','warsh']:
 d=x[edition];name=edition.upper();q.append(f'pub const {name}_VERSE_COUNT: u32 = {len(d["verses"])};')
 q.append(f'pub static {name}_SURAHS: &[Surah] = &[')
 for s in d['surahs']:q.append(f'Surah {{ number: {s["number"]}, name: {r(s["name"])}, first: {s["start"]}, last: {s["end"]} }},')
 q.append('];')
 for unit,rows in d['units'].items():q.append(f'pub static {name}_{unit.upper()}: &[(u32,u32)] = &['+','.join(f'({a},{b})' for a,b in rows)+'];')
Path('work/core-native/quran_data.rs').write_text('\n'.join(q)+'\n','utf-8')
t=['// Generated from the verified JS Tajweed engine and licensed Hafs positional data.','pub static TAJWEED_RULES: &[TajweedRule] = &[']
for c in x['concepts']:
 length=c['length'];length=None if length is None else str(length)
 t.append('TajweedRule { '+f'id:{r(c["id"])},family:{r(c["family"])},name_ar:{r(c["names"]["ar"])},name_en:{r(c["names"]["en"])},aliases:&['+','.join(r(a) for a in c['aliases'])+f'],letters:{("None" if c["letters"] is None else "Some("+r(c["letters"])+")")},harakat:'+('None' if length is None else 'Some('+r(length)+')')+f',definition_ar:{r(c["def"]["ar"])},definition_en:{r(c["def"]["en"])},data_names:&['+','.join(r(a) for a in c['dataNames'])+'],refs:&['+','.join(f'({a},{b})' for a,b in c['refs'])+'] },')
t+= ['];','pub static DATA_RULE_NAMES: &[&str] = &['+','.join(r(row[1]) for row in x['tajweed']['rules'])+'];']
marks=[];offset=[0]
for row in x['tajweed']['verses']:
 marks.extend(row or []);offset.append(len(marks))
t+=['pub static OFFSETS: &[u32] = &['+','.join(map(str,offset))+'];','pub static MARKS: &[(u16,u16,u16)] = &['+','.join(f'({a},{b},{c})' for a,b,c in marks)+'];']
Path('work/core-native/tajweed_data.rs').write_text('\n'.join(t)+'\n','utf-8')
print('quran metadata',Path('work/core-native/quran_data.rs').stat().st_size,'tajweed data',Path('work/core-native/tajweed_data.rs').stat().st_size,'marks',len(marks))
