cmake_minimum_required(VERSION 3.20.0)
find_package(Zephyr REQUIRED HINTS $ENV{ZEPHYR_BASE})
project(ipc_supervisor VERSION 1.0.0)

target_sources(app PRIVATE
  src/main.c
  src/io.c
  src/power.c
  src/monitor.c
  src/host_link.c
  src/config.c
  src/events.c
)
target_include_directories(app PRIVATE src)
