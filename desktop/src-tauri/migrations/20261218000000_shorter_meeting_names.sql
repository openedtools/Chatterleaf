-- Meeting names start with the topic; the list shows the date beside it. The old default format
-- becomes the new one. A format the person wrote stays as it is.
UPDATE naming_settings SET title_format = '{topic}' WHERE title_format = '{date} {topic}';
