# For scripts/deploy.sh: the program is built on the developer's own computer, so this base has to be as new as that one.
FROM fedora:45
COPY --chmod=755 madar /usr/local/bin/madar
COPY faces /app/faces
ENV NUAH_LISTEN=0.0.0.0:3000 NUAH_HOME=/data NUAH_FACES=/app/faces
WORKDIR /app
USER 10001
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=5s --start-period=60s --start-interval=2s --retries=3 CMD ["madar", "healthcheck"]
STOPSIGNAL SIGTERM
ENTRYPOINT ["madar"]
CMD ["serve"]
