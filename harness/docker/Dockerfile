# judge: the real libxml2 2.11.9 + libxslt 1.1.45 in /opt/judge (CI and the hosts image use it).
# hosts: PHP's ext/xsl, lxml and xmlstarlet, all running on the judge's libraries; run.sh swaps in ours. Valgrind is in it too.
# Build from the repo root:  docker build -f harness/docker/Dockerfile --target hosts -t safexslt-hosts harness
FROM ubuntu:24.04 AS judge
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates \
    xz-utils zlib1g-dev liblzma-dev libgcrypt20-dev cmake ninja-build python3 locales \
 && locale-gen en_US.UTF-8 en_GB.UTF-8 de_DE.UTF-8 fr_FR.UTF-8 sv_SE.UTF-8 && rm -rf /var/lib/apt/lists/*
COPY linux/build-judge.sh /tmp/build-judge.sh
RUN bash /tmp/build-judge.sh /opt/judge

FROM judge AS hosts
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends php8.3-cli php8.3-fpm php8.3-xml nginx-light python3-dev python3-venv python3-lxml \
 && rm -rf /var/lib/apt/lists/*
# PHP's own xsl tests, from the release the Ubuntu package is built from.
RUN mkdir -p /src/php && curl -fsSL https://github.com/php/php-src/archive/refs/tags/php-8.3.6.tar.gz \
  | tar xz -C /src/php --strip-components=1 php-src-php-8.3.6/ext/xsl php-src-php-8.3.6/run-tests.php
# lxml built from source against the judge, with its own tests.
RUN python3 -m venv /venv && /venv/bin/pip -q install setuptools wheel "cython>=3.1" \
 && mkdir -p /src/lxml && curl -fsSL https://github.com/lxml/lxml/archive/refs/tags/lxml-6.0.2.tar.gz | tar xz -C /src/lxml --strip-components=1 \
 && cd /src/lxml && WITH_XML2_CONFIG=/opt/judge/bin/xml2-config WITH_XSLT_CONFIG=/opt/judge/bin/xslt-config \
    LDFLAGS=-Wl,-rpath,/opt/judge/lib /venv/bin/python setup.py -q build_ext -i --with-cython -j 6
# xmlstarlet: Ubuntu's program with the examples from its own source package, which are its test suite.
RUN sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/ubuntu.sources && apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends xmlstarlet valgrind libc6-dbg dpkg-dev \
 && mkdir -p /src/xmlstarlet && cd /tmp && apt-get source -qq xmlstarlet && cp -r xmlstarlet-*/examples xmlstarlet-*/tests /src/xmlstarlet/ \
 && rm -rf /tmp/xmlstarlet* /var/lib/apt/lists/*
