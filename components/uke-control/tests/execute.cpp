// SPDX-License-Identifier: MIT
#include "backend.hpp"
#include <cassert>
#include <chrono>
#include <cstring>
#include <ctime>
#include <iostream>
#include <sys/resource.h>

int main(int argc, char** argv) {
    assert(argc==1 || (argc==2 && std::strcmp(argv[1],"--check-pidfd")==0));
    rusage usage_before{},usage_after{};
    assert(getrusage(RUSAGE_SELF,&usage_before)==0);
    const auto started=std::chrono::steady_clock::now();
    const auto cpu=std::clock();
    const auto closed=uke::execute({"/usr/bin/bash","-c","exec 1>&- 2>&-; /usr/bin/sleep 1; exit 7"},4,4096);
    const auto elapsed=std::chrono::steady_clock::now()-started;
    const auto cpu_ms=1000.0*(std::clock()-cpu)/CLOCKS_PER_SEC;
    assert(getrusage(RUSAGE_SELF,&usage_after)==0);
    const auto switches=usage_after.ru_nvcsw-usage_before.ru_nvcsw;
    std::cout<<"Closed output: wall_ms="<<std::chrono::duration_cast<std::chrono::milliseconds>(elapsed).count()
             <<" parent_cpu_ms="<<cpu_ms<<" voluntary_context_switches="<<switches<<std::endl;
    assert(closed.status==7&&closed.output.empty());
    assert(elapsed>=std::chrono::milliseconds(900)&&cpu_ms<250);
    if(argc==2&&switches>=10) {
        std::cerr<<"Child completion still polls after the output pipe closes\n";
        return 1;
    }

    const auto inherited=uke::execute({"/usr/bin/bash","-c","(/usr/bin/sleep 0.1; printf delayed)& exit 7"},2,4096);
    assert(inherited.status==7&&inherited.output=="delayed");

    const auto timeout=uke::execute_bounded({"/usr/bin/bash","-c","exec 1>&- 2>&-; /usr/bin/sleep 5"},1,4096);
    assert(timeout.status==124&&timeout.output.find("time/output limit")!=std::string::npos);
    assert(timeout.timed_out&&!timeout.truncated);
    const auto output=uke::execute({"/usr/bin/printf","%s","literal;$HOME"},2,4096);
    assert(output.status==0&&output.output=="literal;$HOME");
    const auto limited=uke::execute_bounded({"/usr/bin/yes"},2,4096);
    assert(limited.status==124&&limited.output.starts_with("y\ny\n")&&limited.output.size()<4200);
    assert(limited.truncated&&!limited.timed_out);
    for(unsigned repeat=0;repeat<30;++repeat)for(unsigned bytes:{4095U,4096U,4097U,8192U}) {
        const auto finite=uke::execute_bounded({"/usr/bin/head","-c",std::to_string(bytes),"/dev/zero"},2,4096);
        assert(!finite.timed_out);
        assert(finite.truncated==(bytes>4096));
        assert(finite.status==(bytes>4096?124:0));
        if(bytes<=4096)assert(finite.output==std::string(bytes,'\0'));
    }
    const auto empty=uke::execute_bounded({"/usr/bin/true"},2,0);
    assert(empty.status==0&&empty.output.empty()&&!empty.truncated);
    const auto signaled=uke::execute_bounded({"/usr/bin/bash","-c","kill -TERM $$"},2,4096);
    assert(signaled.status==143&&signaled.signal==15);
    std::cout<<"Actual command runner: early EOF, exit status, timeout, literal arguments and output limit passed\n";
}
