import {createRequire} from 'node:module';
import {resolve} from 'node:path';
import {readFileSync,writeFileSync,existsSync} from 'node:fs';
import assert from 'node:assert/strict';
// Optional local verification tools; not application/runtime dependencies.
const require=createRequire(resolve('.tools/schema-validator/package.json'));
const Ajv=require('ajv/dist/2020').default;
const addFormats=require('ajv-formats');
const ajv=new Ajv({strict:true,allErrors:true});addFormats(ajv);
const schema=JSON.parse(readFileSync('schemas/template-v1.schema.json','utf8'));
assert.equal(ajv.validateSchema(schema),true,JSON.stringify(ajv.errors));
const validate=ajv.compile(schema);
const v2=JSON.parse(readFileSync('schemas/template-v2.schema.json','utf8'));
assert.equal(ajv.validateSchema(v2),true,JSON.stringify(ajv.errors));
const validateV2=ajv.compile(v2);
const v3=JSON.parse(readFileSync('schemas/template-v3.schema.json','utf8'));
assert.equal(ajv.validateSchema(v3),true,JSON.stringify(ajv.errors));
const validateV3=ajv.compile(v3);
const fixture=JSON.parse(readFileSync('tests/fixtures/universal-template.json','utf8'));
assert.equal(validate(fixture),true,JSON.stringify(validate.errors));
for(const mutate of [v=>v.version=99,v=>v.unknown=true,v=>v.schedules[0].tasks[0].start='25:00',v=>v.schedules[0].weekdays=[0],v=>v.goals[0].kind='unknown',v=>v.marathons[0].starts_on='2030-02-30']){
 const invalid=structuredClone(fixture);mutate(invalid);assert.equal(validate(invalid),false);
}
const expanded=structuredClone(fixture);
expanded.version=2;
expanded.schedules[0].rules=expanded.rules;
Object.assign(expanded.schedules[0].tasks[0],{weekdays:[1,3],color:'#8056AD',icon:'calendar',comment:'Пример',fold:'earlier'});
assert.equal(validateV2(expanded),true,JSON.stringify(validateV2.errors));
for(const mutate of [v=>v.version=1,v=>v.schedules[0].tasks[0].weekdays=[1,1],v=>v.schedules[0].tasks[0].fold='invalid',v=>v.schedules[0].tasks[0].extra=true]){
 const invalid=structuredClone(expanded);mutate(invalid);assert.equal(validateV2(invalid),false);
}
const marathon=structuredClone(expanded);
marathon.version=3;
marathon.marathons[0].objectives=[{title:'Количество',metric:'manual',target:10,unit:'шт.'}];
assert.equal(validateV3(marathon),true,JSON.stringify(validateV3.errors));
for(const mutate of [v=>v.version=2,v=>v.marathons[0].objectives[0].target=0,v=>v.marathons[0].objectives[0].id='internal']){
 const invalid=structuredClone(marathon);mutate(invalid);assert.equal(validateV3(invalid),false);
}
let privateChecked=false;
let privateMarathonChecked=false;
if(existsSync('.private/templates/personal-template.json')) {
 const privateTemplate=JSON.parse(readFileSync('.private/templates/personal-template.json','utf8'));
 assert.equal(validate(privateTemplate),true,JSON.stringify(validate.errors));privateChecked=true;
}
if(existsSync('.private/templates/personal-template-p5-v3.json')) {
 const privateMarathon=JSON.parse(readFileSync('.private/templates/personal-template-p5-v3.json','utf8'));
 assert.equal(validateV3(privateMarathon),true,'Private v3 does not conform to schema');privateMarathonChecked=true;
}
const result={validator:'Ajv 8.17.1 + ajv-formats 3.0.1',draft:'2020-12',status:'PASS',versions:[1,2,3],schema_valid:true,neutral_fixture:true,invalid_cases_rejected:13,private_template_checked:privateChecked,private_marathon_checked:privateMarathonChecked};
writeFileSync('docs/schema-verification.json',JSON.stringify(result,null,2)+'\n');
console.log('PASS: v1–v3 schemas, valid fixtures and 13 invalid cases; private template checked when present');
