# Uke Control Core 3.70.0

`sudo uke-damon-cold PID ABSOLUTE_FILE --also ABSOLUTE_FILE` selects separate private read-only file mappings in one process. The mappings share a single DAMON cold-advice budget.

On POCO Pad X1 the installed helper ran on two selected mappings with a separate mapping between them. A kernel trace recorded advice attempts within the two selected intervals, and the mapped files were read back unchanged. The signed source RPM retains the complete cumulative sources. [Main COPR 11475404](https://copr.fedorainfracloud.org/coprs/build/11475404/)
