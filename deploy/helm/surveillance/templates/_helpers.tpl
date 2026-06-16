{{- define "surveillance.labels" -}}
app.kubernetes.io/part-of: surveillance
app.kubernetes.io/managed-by: {{ .Release.Service }}
helm.sh/chart: {{ .Chart.Name }}-{{ .Chart.Version }}
{{- end -}}

{{- define "surveillance.image" -}}
{{ .Values.image.registry }}/gs-{{ .component }}:{{ .Values.image.tag }}
{{- end -}}
