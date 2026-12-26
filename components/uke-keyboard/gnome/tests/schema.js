import {groups} from '../extension/options.js';
print('<schemalist>\n  <schema id="org.senemos.Uke.Keyboard" path="/org/senemos/uke/keyboard/">');
for (const [,options] of groups) {
    for (const [key,,value,min,max] of options) {
        const range = min === undefined ? '' : '<range min="'+min+'" max="'+max+'"/>';
        print('    <key name="'+key+'" type="'+(range?'i':'b')+'">'+range+'<default>'+value+'</default></key>');
    }
}
print(`    <key name="language" type="s"><default>'system'</default></key>
    <key name="theme" type="i"><range min="0" max="2"/><default>0</default></key>
    <key name="pins" type="as"><default>[]</default></key>
    <key name="actions" type="as"><default>[]</default></key>
  </schema>
</schemalist>`);
