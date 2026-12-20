FROM postgres:17-alpine
RUN apk add --no-cache restic rclone
COPY *.sh *.sql /opt/
ENV RESTIC_CACHE_DIR=/tmp/cache
ENTRYPOINT ["sh","/opt/runner.sh"]
