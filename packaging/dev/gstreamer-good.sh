#!/usr/bin/bash
set -euo pipefail
mkdir result
p=gstreamer1-plugins-good
g(){ curl -fsSL --retry 3 -m180 --max-filesize "$1" "$2" -o "$3"; }
g 32000000 https://kojipkgs.fedoraproject.org/packages/$p/1.28.10/1.fc46/data/signed/91211fce/src/$p-1.28.10-1.fc46.src.rpm i
echo '8971252bd770d4bb1f51494c695ab4ef9b8e8065a4b2dc2dde360b395bc6d6ee  i'|sha256sum -c
cd result
rpm2cpio ../i|cpio -idm --no-preserve-owner
u=https://raw.githubusercontent.com/MCC45TR/uke-linux-hardware-support/7e50dc2575993f24f02413bbc78c6e93e2904a5a/packaging/families/gstreamer-qcom
g 100000 $u/$p.spec ../b
echo '1c6811f8aab0b367bd1e9a0327deba835a677343a362964a061a2e76ebba4de7  ../b'|sha256sum -c
sed -n '/^Source2:/,/^Patch3:/p' ../b >../a
awk '/^(Source|Patch)/{print $2}' ../a|while read f;do g 100000 "$u/$f" "$f";done
sha256sum 000*patch *.c|sha256sum|grep -q ^b9b17c9f0c594c16140d85aea06f378f0f09f04c6469bdc873e7b5dc70359649
echo '0@@r31POJ4%nSc0@@r?#.]])K6^C$%PjT2]7#ii./990MK=1$RatZMbeOM$PCTAu*nQTDHXNo41L-vf#BOW2wqaonn4lc)J9&Oa[</UKjN#l^4]+b.Z9Qs?m]YGTPPgbVq[vM]AGK!E9}nKeaVUaDY:yG4g3bc/#ek}xO24sU6d+Q+ZG1xIKH[}Z#.b1[76rY[lJxHuVDpoStc!l.0aWmKtJ4qm?*3Z3B1S0dRZwe4Jbm18=SG)5AzceEoo[Q?)63q7rmHvsu0N?Ge{*bux=ePqt?rE7l4A#ibnD+3a!)a>Uir>G(kj+YVT=BL}=b1hG!&3JVA<$lsHGDlw-azm![E(l9V7XQ/ST6W?K+d)/96=Dx5$MhJ[Kx%GOL=)U@eDyDu2qOZq*>.[lZeCbnwE*aC**l56gvQ[6gYVg+T{A3T^aowF7eNUD{*H+4llvjamD1^e#do(FWIz1??^YJ4NpGYp/84qgQK!6oh]!+)sZ(s]bq.a9V:^F=g>u2G)XP*SqM@Kl-&ODyD8Gbw*TX)f*tN{M]42Gs(x{U>J^+p5-&nd<xY^i-n=^i<}A{kB@XQr8-CB}MYOxQn((@*i/tJ>H^+k+e^eEWBxunQ)/BPon}11XFg%92@j?G+h+}JBx.ct.ilA&y5Y:bAXC@pF<biG5E2fgr>BsSxqPpxo8+jpkiHJ@g}%hD$N(.-T/}zJw0wWnq{:<3Lx.B8itvzx<v<w:O-*WGaFZ!&4E3>CPTfrwr:r/5wyJ9ea<IY{.(x6[x.Sj]P<&S8-KA>mFYzd3d=nFRdg+uSKO>H)@{J}tr!*zwPBNx3pl7W4sD.&#ytZbMq7Fq5Dn4(IlL:@#{RWB?edX$6)pQgptd$nxu2Fpzgtc$Fz@@(>Ma4Ol+S^!T>gJm>L4pjVQU!!L8:+h:dW5wW}O414tw]A6PApE7-oF^)#lN3yMvMpEDLNa$YaUCW$BZ:m56Ei11p]ma7MQ6e[hl!M)Rc!B=9PfWzjaws})DH9CsNsL]C@*Mrv8/lpAvxM>H[uUOM<YGaYdw>$-o-<.eXV6ILbf@24.]{3=b>4PvM2wCps/?b^P&uOmp-#YAO>kG}eWIOOJL={jtcE!>].NM.]T[lfV%)-Iw4F*n13<VoJNNl(>9a8UDL]-KGe}w<nx):g:D$ixn$U$arkm?ZM>^m.l4cscNz}(Sfv#6)V]a)XGcx[/47AmDIN}L6c]dAmES%@*cXkujqwyVdwhs-DWW5O<+ue[vL]}J.jD>l^D88i!mkYCK96bL^3Rw}T=#FSbvW+URR]amxT>v<3rh}vFaVH*um04Z60!Z:Cckk!3$$WWWJt%Y>5d^mu7$Ub<ig#7=K*1zXv4xD!{}*h/=fC0{TxqW8MqCTP>f#F2ivvoE@oTbu3cQw]QsqsmErOFMBj+xE<iKiyrNN0Xtc>W0&s+GxCJnx.0$6))c.*SSFBehSQOZCWcIrQf)W8p04(wZ35#xUz^HUV[10B]GSgp5B*ssgam[aiTkiEU@eL]UBtYs4KGMP2F1d@r/@HoDjDu?uQJ:895U{8Z.Ye}p/c6Yt&=f!8GH4[Z!D0ps?qaRsHb=q{Pj[X6e8f1#rCClieUby?7ZaL=Dybk>oTL1^SdXD@7JNWQZoE{1zoar$]jJbJm+R5Ap>o{qu5[RrBS#OuZI9}9)^d#e0fLkH29N7Z(bnZEVNvsX]z3D*8/C-m2)*{d&yve9HL]tPj}t>+cn<81hBO%Xzf5f8exN0aErgV.*gF*7oAgPSA#vrs<8^9HG/P=(zAML6nFuwagy^jEpEa>DT*{I?}rtbx1}X5@JC=XKg$NQ&-p++ioPqX3BrPB8dsvehl/a0r}dk)-hy(v<n-fquQ7(E]kSC#^zV4KNO9y(Mq4F<C/!+:#f@czcibwWu&WmsD}mR68Jbnt2Pji3?0F#5g/Reh$RC$hY{-*?T26J504)?q$]ry{$37buBLp<U72^^Q!mSib&027iwG4!T.6ega7?0y*x)a.:Q>up2AaM//s4LOmUFaCPT&Ajg3?w49S+EhUTi-#?$!vt?SOZ/b5qaB2%S8(Y%-s<t8lx@u)!6-M?XY<l{p}p+Yb0}f0E<Satf..SH.<OGfFbE-9&Uoh?jVwg!vn9u:8i3^fIVYR8/g{(=/I&qb(=AWJtJbzIBC(.Su6:JT-n42DTYeN14WZD[hznso4DtqFt?sY7N]bbT)hG-<jmTnWVraf4eQXJv*8)4GI>D*qWbTygYR2QZ9yF[J?iE3}*^4VyIIk6X-m$k>ynd&z=h+9}O$+}^qcJq9U<Yo[[Hyr%Z@sP+H]3Bvv*W2%iaGjKOgB0WT@]RG9unDYvK=kbZPmmrl?6}YB.9eClVwAft3-8L6=vZTmfMK=@j#%i)FLAo.VIl@E5eAokL9WfF<&^-RjfV)Ls7*mvD9$^T:eO.Uy=GvyuE<^y#[w-k>{Qyne^a]hL$)t8UIoD)oid:9?Mm))UGR&9s+mZqlyGDm01NzpE-*zDtGuw+$)oi^EG%<GNxvO@0hZiol:I(kCdCV.:=Vk3zKqVHo)P{K/RSd}R-=-hF&5<=d6%y}l3eP=6HuOTn^2Kkzsz3QsC2t:-:^bi^RpP!AUltko6v:b!n/GBRP:(1kpAU*Vxd7nO1@Ea<&*vXD[SL(VQx[cUT4PdYZL[GxGAsp}<6AR}LC@s5+(c+5!0-P/Z)Pgcbp(CUL2:DZYVA6B!rd*tSg.(b2)PQWLjBx@w+5b0sP:ACs$AQyahR(o8Bw=/a/#qN8R]>FQ=[-&aSHJA$[@h!K.a[Sp$V{X!{c8Mb%aSj}?K3($cWFD]X2pJ<SY4fsg)%mkjUw=I/h'|basenc -d --z85|xz -dc --single-stream >h.patch
echo 'Patch4: h.patch' >>../a
awk '/^%check/{p=1}/^%changelog/{exit}p' ../b >../t
s=$p.spec
sed -i '/^Release:/s/$/.5.uke/
 /^Source1:/r ../a
 s/^%setup -q /%autosetup -p1 /
 /^%changelog/e cat ../t' $s
for a in '%autosetup -p1 ' 'Patch4: h.patch$' '%check$' 'Release:.*\.5\.uke$';do grep -q "^$a" "$s";done
