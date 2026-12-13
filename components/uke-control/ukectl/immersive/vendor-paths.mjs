// SPDX-License-Identifier: MIT
// Keep the locked media graph private to this crate. The rest of ukectl uses
// Fedora's system registry and its distribution-patched crate versions.
import {readFileSync, writeFileSync, existsSync, readdirSync} from "node:fs";
import {join} from "node:path";
const dir=process.argv[2];
const packages=new Set(readdirSync(join(dir,"vendor")));
for(const name of packages) {
    const file=join(dir,"vendor",name,"Cargo.toml");
    const text=readFileSync(file,"utf8");
    const fixed=text.split(/(?=^\[)/m).map(section=>{
        const key=section.match(/^\[(?:target\..+\.)?(?:dev-|build-)?dependencies\.("?)([\w-]+)\1\]\s*$/m)?.[2];
        if (!key) return section;
        const dependency=section.match(/^package\s*=\s*"([\w-]+)"/m)?.[1]??key;
        if (!packages.has(dependency)) return section;
        if (section.match(/^path\s*=/m)) throw new Error("unexpected dependency path");
        return section.replace("\n",'\npath = "../'+dependency+'"\n');
    }).join("");
    writeFileSync(file,fixed);
}
const root=join(dir,"Cargo.toml");
let text=readFileSync(root,"utf8");
for (const name of ["openjoc-api", "serde_json"]) {
    if(!existsSync(join(dir,"vendor",name,"Cargo.toml"))) throw new Error("incomplete vendor directory");
    const line=new RegExp("^"+name+"\\s*=.*$","m");
    if(!line.test(text)) throw new Error("missing crate "+name);
    text=text.replace(line,name+' = { path = "vendor/'+name+'" }');
}
writeFileSync(root,text);
