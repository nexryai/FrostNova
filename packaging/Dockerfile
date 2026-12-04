# Reproduce the Fedora Copr SRPM and binary build without host toolchains.
# Run from the repository root:
# docker buildx build -f packaging/Dockerfile --output type=local,dest=out/copr .
FROM fedora:45 AS package
RUN dnf -y --setopt=install_weak_deps=False install \
        make rpm-build rpmdevtools git nodejs22-npm \
        cargo rust clang lld llvm gcc-c++ pkgconf-pkg-config \
        gtk3-devel webkit2gtk4.1-devel polkit-devel mpv-devel \
        libepoxy-devel ffmpeg-free-devel desktop-file-utils \
    && dnf clean all
WORKDIR /src
COPY . .
RUN make -f .copr/Makefile srpm outdir=/out spec=packaging/frostnova.spec \
    && dnf -y builddep /out/*.src.rpm \
    && rpmbuild --rebuild --define "_topdir /tmp/rpm" /out/*.src.rpm \
    && cp /tmp/rpm/RPMS/*/*.rpm /out/

FROM scratch
COPY --from=package /out/ /
